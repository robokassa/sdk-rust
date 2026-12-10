use std::fmt;

use crate::{Amount, Client, CustomParameters, Environment, Error, InvoiceId, signature};

const PAYMENT_ENDPOINT: &str = "https://auth.robokassa.ru/Merchant/Index.aspx";

/// язык платёжной страницы
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "http", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "http", serde(rename_all = "lowercase"))]
pub enum Culture {
    /// русский
    Ru,
    /// английский
    En,
}

impl Culture {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
        }
    }
}

/// параметры оплаты, холдирования и необязательной фискализации
#[derive(Clone, Debug)]
#[must_use]
pub struct PaymentRequest {
    amount: Amount,
    invoice_id: Option<InvoiceId>,
    description: Option<String>,
    email: Option<String>,
    culture: Option<Culture>,
    payment_methods: Vec<String>,
    custom_parameters: CustomParameters,
    is_without_free_sale: Option<bool>,
    step_by_step: bool,
    recurring: bool,
    #[cfg(feature = "receipt")]
    receipt: Option<crate::receipts::PaymentReceipt>,
}

impl PaymentRequest {
    /// создаёт запрос с обязательной суммой
    ///
    /// без invoice_id Robokassa назначит номер автоматически
    pub fn new(amount: Amount) -> Self {
        Self {
            amount,
            invoice_id: None,
            description: None,
            email: None,
            culture: None,
            payment_methods: Vec::new(),
            custom_parameters: CustomParameters::new(),
            is_without_free_sale: None,
            step_by_step: false,
            recurring: false,
            #[cfg(feature = "receipt")]
            receipt: None,
        }
    }

    /// добавляет чек, который SDK сериализует, кодирует и включит в подпись
    #[cfg(feature = "receipt")]
    pub fn receipt(mut self, value: crate::receipts::PaymentReceipt) -> Self {
        self.receipt = Some(value);
        self
    }

    /// запрещает автоматический чек «Свободная продажа» при отсутствии Receipt
    pub fn is_without_free_sale(mut self, value: bool) -> Self {
        self.is_without_free_sale = Some(value);
        self
    }

    /// включает двухстадийную оплату и добавляет true в подпись после Receipt
    pub fn step_by_step(mut self, value: bool) -> Self {
        self.step_by_step = value;
        self
    }

    /// помечает первый платёж серии, Recurring передаётся вне строки подписи
    pub fn recurring(mut self, value: bool) -> Self {
        self.recurring = value;
        self
    }

    /// связывает оплату с уникальным номером счёта магазина
    pub fn invoice_id(mut self, value: InvoiceId) -> Self {
        self.invoice_id = Some(value);
        self
    }

    /// задаёт описание длиной до 100 символов
    pub fn description(mut self, value: impl Into<String>) -> Self {
        self.description = Some(value.into());
        self
    }

    /// задаёт email покупателя без предварительного URL-кодирования
    pub fn email(mut self, value: impl Into<String>) -> Self {
        self.email = Some(value.into());
        self
    }

    /// задаёт язык платёжной страницы
    pub fn culture(mut self, value: Culture) -> Self {
        self.culture = Some(value);
        self
    }

    /// задаёт доступные способы оплаты по Alias из GetCurrencies
    pub fn payment_methods(mut self, values: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.payment_methods = values.into_iter().map(Into::into).collect();
        self
    }

    /// задаёт пользовательские параметры для подписи и уведомлений
    pub fn custom_parameters(mut self, values: CustomParameters) -> Self {
        self.custom_parameters = values;
        self
    }
}

impl Client {
    /// локально собирает ссылку на платёжную страницу без сетевого запроса
    ///
    /// возвращает ошибку при дробных копейках или описании длиннее 100 символов
    /// ссылка не подтверждает создание или оплату операции
    pub fn build_payment_url(&self, request: &PaymentRequest) -> Result<String, Error> {
        let form = self.build_payment_form(request)?;
        Ok(format!("{}?{}", form.action(), form.encoded_body()))
    }

    /// локально готовит поля POST-формы, рекомендуемой для передачи объёмного чека
    pub fn build_payment_form(&self, request: &PaymentRequest) -> Result<PaymentForm, Error> {
        if request
            .description
            .as_ref()
            .is_some_and(|v| v.chars().count() > 100)
        {
            return Err(Error::DescriptionTooLong);
        }
        let amount = request.amount.payment_value()?;
        let invoice_id = request
            .invoice_id
            .map(|id| id.to_string())
            .unwrap_or_default();
        #[cfg(feature = "receipt")]
        let receipt = request
            .receipt
            .as_ref()
            .map(|receipt| receipt.encoded_value(request.amount))
            .transpose()?;
        let mut signature_fields = vec![self.merchant_login.as_str(), &amount, &invoice_id];
        #[cfg(feature = "receipt")]
        signature_fields.extend(receipt.as_deref());
        if request.step_by_step {
            signature_fields.push("true");
        }
        let custom = self.payment_custom_parameters(&request.custom_parameters)?;
        let digest = self
            .hash_algorithm
            .sign(&signature_fields, &self.password1, &custom);
        let mut query = PaymentForm::new(PAYMENT_ENDPOINT);
        query
            .append_pair("MerchantLogin", &self.merchant_login)
            .append_pair("OutSum", &amount)
            .append_pair("SignatureValue", &signature::hex(&digest))
            .append_pair("Encoding", "UTF-8");
        if request.invoice_id.is_some() {
            query.append_pair("InvId", &invoice_id);
        }
        if self.environment == Environment::Test {
            query.append_pair("IsTest", "1");
        }
        if request.step_by_step {
            query.append_pair("StepByStep", "true");
        }
        if request.recurring {
            query.append_pair("Recurring", "true");
        }
        if let Some(value) = &request.description {
            query.append_pair("Description", value);
        }
        if let Some(value) = &request.email {
            query.append_pair("Email", value);
        }
        if let Some(value) = request.culture {
            query.append_pair("Culture", value.as_str());
        }
        for value in &request.payment_methods {
            query.append_pair("PaymentMethods", value);
        }
        for (name, value) in custom.iter() {
            query.append_pair(name, value);
        }
        if let Some(value) = request.is_without_free_sale {
            query.append_pair("IsWithoutFreeSale", if value { "true" } else { "false" });
        }
        #[cfg(feature = "receipt")]
        if let Some(value) = &receipt {
            query.append_pair("Receipt", value);
        }
        Ok(query)
    }
}

/// поля платёжной POST-формы, значения ещё требуют HTML-экранирования в шаблоне
#[derive(Clone)]
pub struct PaymentForm {
    action: &'static str,
    fields: Vec<(String, String)>,
}

impl PaymentForm {
    pub(crate) fn new(action: &'static str) -> Self {
        Self {
            action,
            fields: Vec::new(),
        }
    }

    /// адрес отправки формы методом POST
    pub fn action(&self) -> &'static str {
        self.action
    }

    /// пары полей, включая повторяющиеся PaymentMethods
    pub fn fields(&self) -> &[(String, String)] {
        &self.fields
    }

    /// готовое тело application/x-www-form-urlencoded
    pub fn encoded_body(&self) -> String {
        let mut serializer = form_urlencoded::Serializer::new(String::new());
        serializer.extend_pairs(self.fields.iter().map(|(key, value)| (key, value)));
        serializer.finish()
    }

    pub(crate) fn append_pair(&mut self, name: &str, value: &str) -> &mut Self {
        self.fields.push((name.into(), value.into()));
        self
    }
}

impl fmt::Debug for PaymentForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let fields: Vec<_> = self
            .fields
            .iter()
            .map(|(key, value)| {
                (
                    key.as_str(),
                    if key == "Token" {
                        "[redacted]"
                    } else {
                        value.as_str()
                    },
                )
            })
            .collect();
        f.debug_struct("PaymentForm")
            .field("action", &self.action)
            .field("fields", &fields)
            .finish()
    }
}
