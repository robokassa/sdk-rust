use std::fmt;

use zeroize::Zeroizing;

use crate::{
    Amount, Client, Culture, CustomParameters, Environment, Error, InvoiceId, PaymentForm,
    signature,
};

const COF_ENDPOINT: &str = "https://auth.robokassa.ru/Merchant/Payment/CoFPayment";

/// токен OpKey исходной карточной операции, не номер карты и не UUID счёта
#[derive(Clone)]
pub struct SavedCardToken(Zeroizing<String>);

impl SavedCardToken {
    /// принимает непустой OpKey без предварительного кодирования и проверки формата UUID
    pub fn new(op_key: impl Into<String>) -> Result<Self, Error> {
        let value = Zeroizing::new(op_key.into());
        if value.trim().is_empty() {
            return Err(Error::MissingField("Token"));
        }
        Ok(Self(value))
    }

    /// явно открывает исходное значение для передачи провайдеру или хранения приложением
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Debug for SavedCardToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SavedCardToken")
            .field(&"[redacted]")
            .finish()
    }
}

/// параметры платежной страницы по сохранённой карте с обязательными токеном и суммой
#[derive(Clone, Debug)]
#[must_use]
pub struct SavedCardPaymentRequest {
    token: SavedCardToken,
    amount: Amount,
    invoice_id: Option<InvoiceId>,
    description: Option<String>,
    email: Option<String>,
    culture: Option<Culture>,
    result_url2: Option<String>,
    custom_parameters: CustomParameters,
    #[cfg(feature = "receipt")]
    receipt: Option<crate::receipts::PaymentReceipt>,
}

impl SavedCardPaymentRequest {
    /// создаёт запрос, без invoice_id Robokassa назначит номер автоматически
    pub fn new(token: SavedCardToken, amount: Amount) -> Self {
        Self {
            token,
            amount,
            invoice_id: None,
            description: None,
            email: None,
            culture: None,
            result_url2: None,
            custom_parameters: CustomParameters::new(),
            #[cfg(feature = "receipt")]
            receipt: None,
        }
    }

    /// задаёт уникальный номер нового платежа магазина
    pub fn invoice_id(mut self, value: InvoiceId) -> Self {
        self.invoice_id = Some(value);
        self
    }

    /// задаёт описание длиной до 100 символов
    pub fn description(mut self, value: impl Into<String>) -> Self {
        self.description = Some(value.into());
        self
    }

    /// задаёт email покупателя без предварительного кодирования
    pub fn email(mut self, value: impl Into<String>) -> Self {
        self.email = Some(value.into());
        self
    }

    /// задаёт язык платёжной страницы
    pub fn culture(mut self, value: Culture) -> Self {
        self.culture = Some(value);
        self
    }

    /// задаёт исходный дополнительный адрес уведомления без предварительного URL-кодирования
    pub fn result_url2(mut self, value: impl Into<String>) -> Self {
        self.result_url2 = Some(value.into());
        self
    }

    /// задаёт подписываемые пользовательские параметры Shp_*
    pub fn custom_parameters(mut self, value: CustomParameters) -> Self {
        self.custom_parameters = value;
        self
    }

    /// добавляет чек с теми же правилами кодирования и проверки итогов, что и при обычной оплате
    #[cfg(feature = "receipt")]
    pub fn receipt(mut self, value: crate::receipts::PaymentReceipt) -> Self {
        self.receipt = Some(value);
        self
    }
}

impl Client {
    /// локально собирает ссылку CoFPayment без выполнения платежа, только в Production
    pub fn build_saved_card_payment_url(
        &self,
        request: &SavedCardPaymentRequest,
    ) -> Result<String, Error> {
        let form = self.build_saved_card_payment_form(request)?;
        Ok(format!("{}?{}", form.action(), form.encoded_body()))
    }

    /// локально собирает POST-форму CoFPayment, которую приложение отправляет через браузер покупателя
    pub fn build_saved_card_payment_form(
        &self,
        request: &SavedCardPaymentRequest,
    ) -> Result<PaymentForm, Error> {
        if self.environment != Environment::Production {
            return Err(Error::ProductionOnly("CoFPayment"));
        }
        if request
            .description
            .as_ref()
            .is_some_and(|value| value.chars().count() > 100)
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
        if request
            .result_url2
            .as_ref()
            .is_some_and(|value| value.trim().is_empty())
        {
            return Err(Error::MissingField("ResultUrl2"));
        }
        let result_url2 = request
            .result_url2
            .as_deref()
            .map(|value| form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>());
        let mut fields = vec![self.merchant_login.as_str(), &amount, &invoice_id];
        #[cfg(feature = "receipt")]
        fields.extend(receipt.as_deref());
        fields.extend(result_url2.as_deref());
        fields.push(request.token.as_str());
        let custom = self.payment_custom_parameters(&request.custom_parameters)?;
        let digest = self.hash_algorithm.sign(&fields, &self.password1, &custom);
        let mut form = PaymentForm::new(COF_ENDPOINT);
        form.append_pair("MerchantLogin", &self.merchant_login)
            .append_pair("OutSum", &amount)
            .append_pair("SignatureValue", &signature::hex(&digest))
            .append_pair("Token", request.token.as_str());
        if request.invoice_id.is_some() {
            form.append_pair("InvId", &invoice_id);
        }
        if let Some(value) = &request.description {
            form.append_pair("Description", value);
        }
        if let Some(value) = &request.email {
            form.append_pair("Email", value);
        }
        if let Some(value) = request.culture {
            form.append_pair("Culture", value.as_str());
        }
        if let Some(value) = &request.result_url2 {
            form.append_pair("ResultUrl2", value);
        }
        #[cfg(feature = "receipt")]
        if let Some(value) = &receipt {
            form.append_pair("Receipt", value);
        }
        for (name, value) in custom.iter() {
            form.append_pair(name, value);
        }
        Ok(form)
    }
}
