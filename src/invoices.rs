use std::{collections::BTreeMap, fmt, num::NonZeroU32, str::FromStr};

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use url::Url;
use uuid::Uuid;

use crate::{Amount, ApiError, Client, Culture, Environment, Error, InvoiceId};

/// внутренний UUID счёта Robokassa, поле id
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InvoiceUuid(Uuid);

impl FromStr for InvoiceUuid {
    type Err = uuid::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value.parse().map(Self)
    }
}

impl fmt::Display for InvoiceUuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// единственный идентификатор для получения счёта
#[derive(Clone, Copy, Debug, Serialize)]
pub enum InvoiceIdentifier {
    /// внутренний UUID Robokassa
    Id(InvoiceUuid),
    /// номер счёта магазина
    InvId(InvoiceId),
}

/// единственный идентификатор для деактивации счёта
#[derive(Clone, Debug, Serialize)]
pub enum DeactivationTarget {
    /// внутренний UUID Robokassa
    Id(InvoiceUuid),
    /// номер счёта магазина
    InvId(InvoiceId),
    /// последний сегмент ссылки на оплату
    EncodedId(String),
}

impl From<InvoiceIdentifier> for DeactivationTarget {
    fn from(value: InvoiceIdentifier) -> Self {
        match value {
            InvoiceIdentifier::Id(id) => Self::Id(id),
            InvoiceIdentifier::InvId(id) => Self::InvId(id),
        }
    }
}

/// тип платёжной ссылки
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String")]
#[non_exhaustive]
pub enum InvoiceType {
    /// одноразовая
    #[default]
    OneTime,
    /// многоразовая
    Reusable,
    /// новый строковый тип ссылки, исходное значение сохраняется
    #[serde(untagged)]
    Unknown(String),
}

impl From<String> for InvoiceType {
    fn from(value: String) -> Self {
        match value.as_str() {
            "OneTime" => Self::OneTime,
            "Reusable" => Self::Reusable,
            _ => Self::Unknown(value),
        }
    }
}

/// статус счёта Invoice API
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String")]
#[non_exhaustive]
pub enum InvoiceStatus {
    /// оплачен
    Paid,
    /// истёк срок или ссылка деактивирована
    Expired,
    /// не оплачен
    NotPaid,
    /// новый строковый статус, который нельзя считать подтверждением оплаты
    #[serde(untagged)]
    Unknown(String),
}

impl From<String> for InvoiceStatus {
    fn from(value: String) -> Self {
        match value.as_str() {
            "Paid" => Self::Paid,
            "Expired" => Self::Expired,
            "NotPaid" => Self::NotPaid,
            _ => Self::Unknown(value),
        }
    }
}

/// метод перехода на дополнительный URL
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum RedirectMethod {
    /// GET
    Get,
    /// POST
    Post,
}

/// дополнительный адрес возврата покупателя
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct RedirectData {
    /// абсолютный URL без предварительного кодирования
    pub url: Url,
    /// метод перехода
    pub method: RedirectMethod,
}

/// дополнительные параметры оплаты, режим задаётся только через Client
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct InvoiceParameters {
    /// токен OpKey исходной карточной операции для оплаты по сохранённой карте
    pub token: Option<crate::saved_card::SavedCardToken>,
    /// первый платёж рекуррентной серии, true передаётся строкой в AdditionalParameters
    pub recurring: bool,
    /// двухстадийная оплата, true передаётся строкой в AdditionalParameters
    pub step_by_step: bool,
    /// email покупателя
    pub email: Option<String>,
    /// предпочтительный способ оплаты
    pub inc_curr_label: Option<String>,
    /// разрешённые способы оплаты, SDK преобразует список в JSON-строку
    pub payment_methods: Vec<String>,
    /// дополнительный серверный callback
    pub result_url2: Option<String>,
    /// дополнительный URL успешного возврата
    pub success_url2: Option<String>,
    /// метод успешного возврата
    pub success_url2_method: Option<RedirectMethod>,
    /// дополнительный URL возврата после ошибки
    pub fail_url2: Option<String>,
    /// метод возврата после ошибки
    pub fail_url2_method: Option<RedirectMethod>,
}

impl InvoiceParameters {
    fn to_map(&self, environment: Environment) -> Result<BTreeMap<String, String>, ApiError> {
        let exclusive_modes = [self.step_by_step, self.recurring, self.token.is_some()];
        if exclusive_modes
            .into_iter()
            .filter(|enabled| *enabled)
            .count()
            > 1
        {
            return Err(Error::InvalidParameter(
                "StepByStep, Recurring and Token are mutually exclusive",
            )
            .into());
        }
        let mut values = BTreeMap::new();
        if environment == Environment::Test {
            values.insert("IsTest".into(), "1".into());
        }
        if self.step_by_step {
            values.insert("StepByStep".into(), "true".into());
        }
        if self.recurring {
            values.insert("Recurring".into(), "true".into());
        }
        if let Some(token) = &self.token {
            values.insert("Token".into(), token.as_str().to_owned());
        }
        for (key, value) in [
            ("Email", &self.email),
            ("IncCurrLabel", &self.inc_curr_label),
            ("ResultURL2", &self.result_url2),
            ("SuccessUrl2", &self.success_url2),
            ("FailUrl2", &self.fail_url2),
        ] {
            if let Some(value) = value {
                values.insert(key.into(), value.clone());
            }
        }
        if !self.payment_methods.is_empty() {
            values.insert(
                "PaymentMethods".into(),
                serde_json::to_string(&self.payment_methods)?,
            );
        }
        for (key, value) in [
            ("SuccessUrl2Method", self.success_url2_method),
            ("FailUrl2Method", self.fail_url2_method),
        ] {
            if let Some(method) = value {
                values.insert(
                    key.into(),
                    match method {
                        RedirectMethod::Get => "GET",
                        RedirectMethod::Post => "POST",
                    }
                    .into(),
                );
            }
        }
        Ok(values)
    }
}

/// параметры создания счёта, MerchantLogin и IsTest добавляет клиент
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct CreateInvoiceRequest {
    /// одноразовая или многоразовая ссылка
    pub invoice_type: InvoiceType,
    /// номер счёта магазина, без него номер назначит Robokassa
    #[serde(rename = "InvId", skip_serializing_if = "Option::is_none")]
    pub invoice_id: Option<InvoiceId>,
    /// сумма, может отсутствовать при передаче позиций
    #[serde(rename = "OutSum", skip_serializing_if = "Option::is_none")]
    pub amount: Option<Amount>,
    /// язык платёжной страницы
    #[serde(skip_serializing_if = "Option::is_none")]
    pub culture: Option<Culture>,
    /// дата истечения с часовым поясом
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub expiration_date: Option<OffsetDateTime>,
    /// описание заказа
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// внутренний комментарий магазина
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merchant_comments: Option<String>,
    /// служебные данные, сохраняемые со счётом
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub user_fields: BTreeMap<String, String>,
    /// позиции для фискализации, Cost является ценой единицы
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub invoice_items: Vec<InvoiceItem>,
    /// дополнительные данные успешного возврата
    #[serde(skip_serializing_if = "Option::is_none")]
    pub success_url2_data: Option<RedirectData>,
    /// дополнительные данные возврата после ошибки
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fail_url2_data: Option<RedirectData>,
    /// способы оплаты, доступные для счёта
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// распределение суммы для фискализации
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub payments: Vec<InvoicePayment>,
    /// дополнительный реквизит чека
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_user_property: Option<InvoiceCustomUserProperty>,
    /// запрет автоматической позиции «Свободная продажа»
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_without_free_sale: Option<bool>,
    /// система налогообложения
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sno: Option<String>,
    /// родительская операция для связанной фискализации
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fiscal_parent_op_id: Option<i64>,
    /// строковые параметры платёжной формы
    #[serde(skip)]
    pub additional_parameters: InvoiceParameters,
}

impl CreateInvoiceRequest {
    /// создаёт одноразовый счёт с заданной суммой
    pub fn new(amount: Amount) -> Self {
        Self {
            amount: Some(amount),
            ..Self::from_items(Vec::new())
        }
    }

    /// создаёт счёт, сумму которого Robokassa определит по позициям
    pub fn from_items(items: Vec<InvoiceItem>) -> Self {
        Self {
            invoice_type: InvoiceType::OneTime,
            invoice_id: None,
            amount: None,
            culture: None,
            expiration_date: None,
            description: None,
            merchant_comments: None,
            user_fields: BTreeMap::new(),
            invoice_items: items,
            success_url2_data: None,
            fail_url2_data: None,
            aliases: Vec::new(),
            payments: Vec::new(),
            custom_user_property: None,
            is_without_free_sale: None,
            sno: None,
            fiscal_parent_op_id: None,
            additional_parameters: InvoiceParameters::default(),
        }
    }

    fn validate(&self) -> Result<(), Error> {
        if self.amount.is_none() && self.invoice_items.is_empty() {
            return Err(Error::MissingField("OutSum or InvoiceItems"));
        }
        for item in &self.invoice_items {
            item.validate()?;
        }
        Ok(())
    }

    pub(crate) fn payload(&self, client: &Client) -> Result<serde_json::Value, ApiError> {
        self.validate()?;
        let mut value = serde_json::to_value(self)?;
        if client.sdk_marker_missing(
            self.user_fields
                .get(crate::client::SDK_MARKER_NAME)
                .map(String::as_str),
        )? {
            let mut user_fields = self.user_fields.clone();
            user_fields.insert(
                crate::client::SDK_MARKER_NAME.into(),
                crate::client::SDK_MARKER_VALUE.into(),
            );
            value["UserFields"] = serde_json::to_value(user_fields)?;
        }
        value["MerchantLogin"] = client.merchant_login.clone().into();
        value["AdditionalParameters"] =
            serde_json::to_value(self.additional_parameters.to_map(client.environment)?)?;
        Ok(value)
    }
}

/// позиция счёта Invoice API с точными десятичными количеством и ценой
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct InvoiceItem {
    /// название товара или услуги
    pub name: String,
    /// положительное количество, может быть дробным
    #[serde(with = "rust_decimal::serde::arbitrary_precision")]
    pub quantity: Decimal,
    /// неотрицательная цена одной единицы
    #[serde(with = "rust_decimal::serde::arbitrary_precision")]
    pub cost: Decimal,
    /// ставка НДС из документации по фискализации
    pub tax: String,
    /// признак способа расчёта
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment_method: Option<String>,
    /// признак предмета расчёта
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment_object: Option<String>,
    /// код маркировки
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nomenclature_code: Option<String>,
    /// сведения об агенте
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_info: Option<InvoiceAgentInfo>,
    /// сведения о поставщике
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supplier_info: Option<InvoiceSupplierInfo>,
    /// признак неагентской позиции
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_non_agent_item: Option<bool>,
}

impl InvoiceItem {
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.quantity <= Decimal::ZERO {
            return Err(Error::InvalidParameter("InvoiceItems.Quantity"));
        }
        if self.cost < Decimal::ZERO {
            return Err(Error::InvalidParameter("InvoiceItems.Cost"));
        }
        Ok(())
    }

    /// задаёт обязательные поля позиции, ограничения проверяются перед отправкой
    pub fn new(
        name: impl Into<String>,
        quantity: Decimal,
        cost: Decimal,
        tax: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            quantity,
            cost,
            tax: tax.into(),
            payment_method: None,
            payment_object: None,
            nomenclature_code: None,
            agent_info: None,
            supplier_info: None,
            is_non_agent_item: None,
        }
    }
}

/// сведения об агенте
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct InvoiceAgentInfo {
    /// тип агента
    #[serde(rename = "Type", skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
}

/// сведения о поставщике
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct InvoiceSupplierInfo {
    /// название поставщика
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// ИНН
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inn: Option<String>,
    /// телефоны
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phones: Vec<String>,
}

/// распределение суммы по типу платежа для фискализации
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct InvoicePayment {
    /// тип платежа из контракта Invoice API
    #[serde(rename = "Type", skip_serializing_if = "Option::is_none")]
    pub payment_type: Option<String>,
    /// точная сумма
    #[serde(with = "crate::json_decimal")]
    pub sum: Decimal,
}

/// дополнительная информация, отображаемая в фискальном чеке
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct InvoiceCustomUserProperty {
    /// название реквизита
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// значение реквизита
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// фильтры списка счетов, обязательные поля заполняет конструктор
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct InvoiceFilter {
    /// номер страницы, начиная с 1
    pub current_page: NonZeroU32,
    /// количество записей на странице
    pub page_size: NonZeroU32,
    /// искомые статусы
    pub invoice_statuses: Vec<InvoiceStatus>,
    /// начало периода создания
    #[serde(with = "time::serde::rfc3339")]
    pub date_from: OffsetDateTime,
    /// конец периода создания
    #[serde(with = "time::serde::rfc3339")]
    pub date_to: OffsetDateTime,
    /// направление сортировки
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_ascending: Option<bool>,
    /// типы ссылок
    pub invoice_types: Vec<InvoiceType>,
    /// доступные способы оплаты
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// фактически использованные способы оплаты
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub payment_aliases: Vec<String>,
    /// поисковая строка
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keywords: Option<String>,
    /// нижняя граница суммы
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_decimal_option"
    )]
    pub sum_from: Option<Decimal>,
    /// верхняя граница суммы
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_decimal_option"
    )]
    pub sum_to: Option<Decimal>,
}

impl InvoiceFilter {
    /// создаёт фильтр всех статусов и типов ссылок, первая страница содержит 20 записей
    pub fn new(date_from: OffsetDateTime, date_to: OffsetDateTime) -> Self {
        Self {
            current_page: NonZeroU32::MIN,
            page_size: NonZeroU32::MIN.saturating_add(19),
            invoice_statuses: vec![
                InvoiceStatus::Paid,
                InvoiceStatus::Expired,
                InvoiceStatus::NotPaid,
            ],
            date_from,
            date_to,
            is_ascending: None,
            invoice_types: vec![InvoiceType::OneTime, InvoiceType::Reusable],
            aliases: Vec::new(),
            payment_aliases: Vec::new(),
            keywords: None,
            sum_from: None,
            sum_to: None,
        }
    }

    fn validate(&self) -> Result<(), Error> {
        if self.date_from > self.date_to {
            return Err(Error::InvalidParameter("DateFrom must not exceed DateTo"));
        }
        if let (Some(from), Some(to)) = (self.sum_from, self.sum_to)
            && from > to
        {
            return Err(Error::InvalidParameter("SumFrom must not exceed SumTo"));
        }
        Ok(())
    }
}

fn serialize_decimal_option<S: serde::Serializer>(
    value: &Option<Decimal>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(value) => rust_decimal::serde::arbitrary_precision::serialize(value, serializer),
        None => serializer.serialize_none(),
    }
}

/// запрос email-уведомления о счёте
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct NotifyCustomerRequest {
    /// номер счёта магазина
    #[serde(rename = "InvId")]
    pub invoice_id: InvoiceId,
    /// email покупателя
    #[serde(
        rename = "CustomerNotificationEmail",
        skip_serializing_if = "Option::is_none"
    )]
    pub email: Option<String>,
    /// имя покупателя
    #[serde(
        rename = "CustomerNotificationName",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<String>,
    /// телефон покупателя
    #[serde(
        rename = "CustomerNotificationPhone",
        skip_serializing_if = "Option::is_none"
    )]
    pub phone: Option<String>,
}

impl NotifyCustomerRequest {
    /// создаёт запрос с обязательным номером счёта
    pub fn new(invoice_id: InvoiceId) -> Self {
        Self {
            invoice_id,
            email: None,
            name: None,
            phone: None,
        }
    }
}

/// созданный счёт, все три значения следует сохранить вместе с заказом
#[derive(Clone, Debug, Deserialize)]
#[non_exhaustive]
pub struct CreatedInvoice {
    /// внутренний UUID
    pub id: InvoiceUuid,
    /// номер счёта магазина
    #[serde(rename = "invId")]
    pub invoice_id: InvoiceId,
    /// URL оплаты
    pub url: Url,
}

/// страница счетов и общее количество совпадений
#[derive(Clone, Debug, Deserialize)]
#[non_exhaustive]
pub struct InvoicePage {
    /// найденные счета текущей страницы
    #[serde(rename = "invoiceInformationList")]
    pub invoices: Vec<InvoiceInformation>,
    /// общее количество счетов по фильтру
    pub total: u64,
}

/// сведения о счёте из Invoice API
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct InvoiceInformation {
    /// внутренний UUID
    pub id: InvoiceUuid,
    /// номер счёта магазина
    #[serde(rename = "invId")]
    pub invoice_id: InvoiceId,
    /// тип ссылки
    pub invoice_type: InvoiceType,
    /// дата создания
    #[serde(with = "time::serde::rfc3339")]
    pub created: OffsetDateTime,
    /// дата изменения
    #[serde(with = "time::serde::rfc3339")]
    pub modified: OffsetDateTime,
    /// логин магазина
    pub merchant_login: Option<String>,
    /// язык страницы
    pub culture: Option<String>,
    /// точная сумма счёта
    #[serde(rename = "outSum")]
    pub amount: Amount,
    /// дата истечения
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expiration_date: Option<OffsetDateTime>,
    /// описание
    pub description: Option<String>,
    /// родительская операция для фискализации
    pub fiscal_parent_op_id: Option<i32>,
    /// внутренний комментарий
    pub merchant_comments: Option<String>,
    /// позиции в формате ответа API, их внутренняя схема не ограничена OpenAPI
    pub invoice_items: Vec<BTreeMap<String, serde_json::Value>>,
    /// адрес email-уведомления
    pub customer_notification_email: Option<String>,
    /// признак отправленного уведомления
    pub is_customer_notification_email_sent: bool,
    /// связанная платёжная операция
    pub op_id: Option<i32>,
    /// использованный способ оплаты
    pub payment_method: Option<String>,
    /// состояние счёта
    pub invoice_status: InvoiceStatus,
    /// полная ссылка на оплату
    pub invoice_payment_url: Option<Url>,
    /// короткая ссылка на оплату
    pub short_invoice_payment_url: Option<Url>,
    /// данные успешного возврата
    pub success_url2_data: Option<RedirectData>,
    /// данные возврата после ошибки
    pub fail_url2_data: Option<RedirectData>,
    /// доступные способы оплаты
    pub aliases: Vec<String>,
    /// фактический способ оплаты
    pub payment_alias: Option<String>,
    /// маскированный номер карты
    pub payment_card_number: Option<String>,
    /// служебные данные магазина
    pub user_fields: BTreeMap<String, String>,
    /// распределение суммы по типам платежа
    pub payments: Vec<InvoicePayment>,
    /// дополнительный реквизит чека
    pub custom_user_property: Option<InvoiceCustomUserProperty>,
    /// запрет свободной продажи
    pub is_without_free_sale: bool,
    /// дополнительные строковые параметры
    pub additional_parameters: Option<BTreeMap<String, String>>,
}

#[derive(Serialize)]
struct MerchantPayload<'a, T> {
    #[serde(rename = "MerchantLogin")]
    merchant_login: &'a str,
    #[serde(flatten)]
    request: &'a T,
}

#[derive(Deserialize)]
struct InformationResponse {
    #[serde(rename = "invoiceInformation")]
    invoice: InvoiceInformation,
}

#[derive(Deserialize)]
struct ActionResponse {}

impl Client {
    /// создаёт счёт и возвращает UUID, номер магазина и ссылку на оплату
    ///
    /// сумма либо позиции обязательны, при таймауте не повторяйте создание вслепую
    pub async fn create_invoice(
        &self,
        request: &CreateInvoiceRequest,
    ) -> Result<CreatedInvoice, ApiError> {
        self.invoice_request("CreateInvoice", &request.payload(self)?)
            .await
    }

    /// получает один счёт по UUID или номеру магазина
    pub async fn get_invoice(
        &self,
        identifier: InvoiceIdentifier,
    ) -> Result<InvoiceInformation, ApiError> {
        let response: InformationResponse = self
            .invoice_request(
                "GetInvoiceInformation",
                &MerchantPayload {
                    merchant_login: &self.merchant_login,
                    request: &identifier,
                },
            )
            .await?;
        Ok(response.invoice)
    }

    /// получает страницу счетов с обязательным диапазоном дат
    pub async fn list_invoices(&self, filter: &InvoiceFilter) -> Result<InvoicePage, ApiError> {
        filter.validate()?;
        self.invoice_request(
            "GetInvoiceInformationList",
            &MerchantPayload {
                merchant_login: &self.merchant_login,
                request: filter,
            },
        )
        .await
    }

    /// деактивирует ссылку по одному идентификатору
    pub async fn deactivate_invoice(&self, target: DeactivationTarget) -> Result<(), ApiError> {
        if matches!(&target, DeactivationTarget::EncodedId(value) if value.is_empty()) {
            return Err(Error::InvalidParameter("EncodedId").into());
        }
        let _: ActionResponse = self
            .invoice_request(
                "DeactivateInvoice",
                &MerchantPayload {
                    merchant_login: &self.merchant_login,
                    request: &target,
                },
            )
            .await?;
        Ok(())
    }

    /// запрашивает отправку email-уведомления покупателю, без автоматического повтора
    pub async fn notify_invoice_customer(
        &self,
        request: &NotifyCustomerRequest,
    ) -> Result<(), ApiError> {
        let _: ActionResponse = self
            .invoice_request(
                "NotifyCustomer",
                &MerchantPayload {
                    merchant_login: &self.merchant_login,
                    request,
                },
            )
            .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "invoice_tests.rs"]
mod tests;
