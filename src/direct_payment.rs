use crate::receipts::PaymentReceipt;
use crate::{Amount, Client, Culture, Environment, Error, InvoiceId, PaymentForm, signature};

const ENDPOINT: &str = "https://auth.robokassa.ru/Merchant/Payment/DirectPayment";

/// способы, явно поддержанные схемой DirectPayment
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DirectPaymentMethod {
    /// система быстрых платежей
    Sbp,
    /// оплата через SberPay
    SberPay,
    /// оплата через Подели
    Podeli,
    /// оплата через ОТП
    Otp,
    /// оплата через Яндекс Сплит
    YandexPaySplit,
    /// оплата через Мокка
    Mokka,
}

impl DirectPaymentMethod {
    /// возвращает Alias для IncCurrLabel и сопоставления с GetCurrencies
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sbp => "SBP",
            Self::SberPay => "SberPay",
            Self::Podeli => "Podeli",
            Self::Otp => "OTP",
            Self::YandexPaySplit => "YandexPaySplit",
            Self::Mokka => "Mokka",
        }
    }
}

/// параметры подписанного варианта DirectPayment
#[derive(Clone, Debug)]
#[must_use]
pub struct DirectPaymentParameters {
    amount: Amount,
    method: DirectPaymentMethod,
    invoice_id: Option<InvoiceId>,
    description: Option<String>,
    email: Option<String>,
    culture: Option<Culture>,
    receipt: Option<PaymentReceipt>,
}

impl DirectPaymentParameters {
    /// задаёт сумму и один способ оплаты, email проверяется при сборке
    pub fn new(amount: Amount, method: DirectPaymentMethod) -> Self {
        Self {
            amount,
            method,
            invoice_id: None,
            description: None,
            email: None,
            culture: None,
            receipt: None,
        }
    }
    /// задаёт новый номер счёта магазина
    pub fn invoice_id(mut self, value: InvoiceId) -> Self {
        self.invoice_id = Some(value);
        self
    }
    /// задаёт описание до 100 символов
    pub fn description(mut self, value: impl Into<String>) -> Self {
        self.description = Some(value.into());
        self
    }
    /// задаёт email, обязательный для всех способов кроме Podeli
    pub fn email(mut self, value: impl Into<String>) -> Self {
        self.email = Some(value.into());
        self
    }
    /// задаёт язык интерфейса
    pub fn culture(mut self, value: Culture) -> Self {
        self.culture = Some(value);
        self
    }
    /// добавляет рекомендованную номенклатуру с обычными правилами Receipt
    pub fn receipt(mut self, value: PaymentReceipt) -> Self {
        self.receipt = Some(value);
        self
    }
}

/// ровно один режим DirectPayment, без смешивания invoice и подписанных параметров
#[derive(Clone, Debug)]
#[must_use]
pub struct DirectPaymentRequest {
    mode: Mode,
}

#[derive(Clone, Debug)]
enum Mode {
    Signed(DirectPaymentParameters),
    Invoice {
        token: String,
        method: DirectPaymentMethod,
    },
}

impl DirectPaymentRequest {
    /// создаёт подписанный запрос нового платежа
    pub fn signed(parameters: DirectPaymentParameters) -> Self {
        Self {
            mode: Mode::Signed(parameters),
        }
    }

    /// принимает последний сегмент ссылки CreateInvoice, не UUID id и не номер invId
    pub fn from_invoice_token(
        token: impl Into<String>,
        method: DirectPaymentMethod,
    ) -> Result<Self, Error> {
        let token = token.into();
        if token.trim().is_empty() {
            return Err(Error::MissingField("invoice"));
        }
        Ok(Self {
            mode: Mode::Invoice { token, method },
        })
    }

    /// извлекает и однократно декодирует последний сегмент URL из ответа CreateInvoice
    pub fn from_invoice_url(url: &url::Url, method: DirectPaymentMethod) -> Result<Self, Error> {
        let segment = url
            .path_segments()
            .and_then(|mut segments| segments.next_back())
            .filter(|segment| !segment.is_empty())
            .ok_or(Error::MissingField("invoice"))?;
        let token = percent_encoding::percent_decode_str(segment)
            .decode_utf8()
            .map_err(|_| Error::InvalidParameter("invoice URL is not UTF-8"))?;
        Self::from_invoice_token(token.into_owned(), method)
    }
}

impl Client {
    /// локально готовит GET-ссылку на промежуточную страницу с отправкой POST
    pub fn build_direct_payment_url(
        &self,
        request: &DirectPaymentRequest,
    ) -> Result<String, Error> {
        let form = self.build_direct_payment_form(request)?;
        Ok(format!("{}?{}", form.action(), form.encoded_body()))
    }

    /// локально готовит POST-форму для браузера, без запуска операции и без добавления SDK-метки
    pub fn build_direct_payment_form(
        &self,
        request: &DirectPaymentRequest,
    ) -> Result<PaymentForm, Error> {
        if self.environment != Environment::Production {
            return Err(Error::ProductionOnly("DirectPayment"));
        }
        let mut form = PaymentForm::new(ENDPOINT);
        match &request.mode {
            Mode::Invoice { token, method } => {
                form.append_pair("invoice", token)
                    .append_pair("IncCurrLabel", method.as_str());
            }
            Mode::Signed(parameters) => {
                if parameters
                    .description
                    .as_ref()
                    .is_some_and(|value| value.chars().count() > 100)
                {
                    return Err(Error::DescriptionTooLong);
                }
                if parameters
                    .email
                    .as_ref()
                    .is_some_and(|value| value.trim().is_empty())
                    || (parameters.method != DirectPaymentMethod::Podeli
                        && parameters.email.is_none())
                {
                    return Err(Error::MissingField("Email"));
                }
                let amount = parameters.amount.payment_value()?;
                let invoice_id = parameters
                    .invoice_id
                    .map(|id| id.to_string())
                    .unwrap_or_default();
                let receipt = parameters
                    .receipt
                    .as_ref()
                    .map(|receipt| receipt.encoded_value(parameters.amount))
                    .transpose()?;
                let mut fields = vec![self.merchant_login.as_str(), &amount, &invoice_id];
                fields.extend(receipt.as_deref());
                let digest = self.hash_algorithm.sign(
                    &fields,
                    &self.password1,
                    &crate::CustomParameters::new(),
                );
                form.append_pair("MerchantLogin", &self.merchant_login)
                    .append_pair("OutSum", &amount)
                    .append_pair("SignatureValue", &signature::hex(&digest))
                    .append_pair("IncCurrLabel", parameters.method.as_str());
                if parameters.invoice_id.is_some() {
                    form.append_pair("InvoiceID", &invoice_id);
                }
                if let Some(value) = &parameters.description {
                    form.append_pair("Description", value);
                }
                if let Some(value) = &parameters.email {
                    form.append_pair("Email", value);
                }
                if let Some(value) = parameters.culture {
                    form.append_pair("Culture", value.as_str());
                }
                if let Some(value) = &receipt {
                    form.append_pair("Receipt", value);
                }
            }
        }
        Ok(form)
    }
}
