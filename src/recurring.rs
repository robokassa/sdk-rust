use serde::Deserialize;

use crate::receipts::PaymentReceipt;
use crate::{Amount, ApiError, Client, CustomParameters, Environment, Error, InvoiceId, signature};

const RECURRING_ENDPOINT: &str = "https://auth.robokassa.ru/Merchant/Recurring";

/// дочернее списание по успешно оплаченной материнской операции с Recurring=true
#[derive(Clone, Debug)]
#[must_use]
pub struct RecurringPaymentRequest {
    invoice_id: InvoiceId,
    previous_invoice_id: InvoiceId,
    amount: Amount,
    description: Option<String>,
    receipt: Option<PaymentReceipt>,
    custom_parameters: CustomParameters,
}

impl RecurringPaymentRequest {
    /// задаёт новый номер дочерней операции, номер первого платежа серии и точную сумму
    pub fn new(invoice_id: InvoiceId, previous_invoice_id: InvoiceId, amount: Amount) -> Self {
        Self {
            invoice_id,
            previous_invoice_id,
            amount,
            description: None,
            receipt: None,
            custom_parameters: CustomParameters::new(),
        }
    }

    /// задаёт описание платежа длиной до 100 символов
    pub fn description(mut self, value: impl Into<String>) -> Self {
        self.description = Some(value.into());
        self
    }

    /// добавляет чек, сериализуемый и включаемый в подпись как при обычной оплате
    pub fn receipt(mut self, value: PaymentReceipt) -> Self {
        self.receipt = Some(value);
        self
    }

    /// задаёт подписываемые пользовательские параметры Shp_*
    pub fn custom_parameters(mut self, value: CustomParameters) -> Self {
        self.custom_parameters = value;
        self
    }
}

/// созданная дочерняя операция, ответ сервиса ещё не подтверждает успешное списание
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct CreatedRecurringPayment {
    /// номер для проверки состояния и сопоставления уведомлений
    pub invoice_id: InvoiceId,
}

/// описание ошибки рекуррентного сервиса в формате application/problem+json
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct RecurringProblem {
    /// исходный URI типа ошибки
    #[serde(rename = "type")]
    pub type_uri: String,
    /// заголовок ошибки
    pub title: String,
    /// статус из JSON, фактический HTTP-статус хранится отдельно в ApiError
    pub status: i32,
    /// подробное сообщение сервиса
    pub detail: String,
    /// идентификатор места возникновения ошибки
    pub instance: String,
    /// идентификатор трассировки, если он передан
    pub trace_id: Option<String>,
}

impl Client {
    /// создаёт дочернюю операцию без участия покупателя, только в Production
    ///
    /// не повторяет запрос автоматически, результат списания проверяется по InvoiceID
    pub async fn create_recurring_payment(
        &self,
        request: &RecurringPaymentRequest,
    ) -> Result<CreatedRecurringPayment, ApiError> {
        self.recurring_payment_at(request, RECURRING_ENDPOINT).await
    }

    fn recurring_form(&self, request: &RecurringPaymentRequest) -> Result<String, ApiError> {
        if self.environment != Environment::Production {
            return Err(Error::ProductionOnly("Recurring").into());
        }
        if request.invoice_id == request.previous_invoice_id {
            return Err(
                Error::InvalidParameter("InvoiceID must differ from PreviousInvoiceID").into(),
            );
        }
        if request
            .description
            .as_ref()
            .is_some_and(|value| value.chars().count() > 100)
        {
            return Err(Error::DescriptionTooLong.into());
        }
        let amount = request.amount.payment_value()?;
        let invoice_id = request.invoice_id.to_string();
        let receipt = request
            .receipt
            .as_ref()
            .map(|receipt| receipt.encoded_value(request.amount))
            .transpose()?;
        let mut fields = vec![self.merchant_login.as_str(), &amount, &invoice_id];
        fields.extend(receipt.as_deref());
        let custom = self.payment_custom_parameters(&request.custom_parameters)?;
        let digest = self.hash_algorithm.sign(&fields, &self.password1, &custom);
        let mut form = form_urlencoded::Serializer::new(String::new());
        form.append_pair("MerchantLogin", &self.merchant_login)
            .append_pair("InvoiceID", &invoice_id)
            .append_pair(
                "PreviousInvoiceID",
                &request.previous_invoice_id.to_string(),
            )
            .append_pair("OutSum", &amount)
            .append_pair("SignatureValue", &signature::hex(&digest));
        if let Some(description) = &request.description {
            form.append_pair("Description", description);
        }
        if let Some(receipt) = &receipt {
            form.append_pair("Receipt", receipt);
        }
        for (name, value) in custom.iter() {
            form.append_pair(name, value);
        }
        Ok(form.finish())
    }

    async fn recurring_payment_at(
        &self,
        request: &RecurringPaymentRequest,
        endpoint: &str,
    ) -> Result<CreatedRecurringPayment, ApiError> {
        let body = self.recurring_form(request)?;
        let request_builder = self
            .http_client
            .post(endpoint)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .header(
                reqwest::header::ACCEPT,
                "text/plain, application/problem+json",
            )
            .body(body);
        let response = self.execute_api_response(request_builder).await?;
        let status = response.status().as_u16();
        let body = response
            .bytes()
            .await
            .map_err(|error| ApiError::Transport(error.without_url()))?;
        decode_response(status, &body, request.invoice_id)
    }
}

fn decode_response(
    status: u16,
    body: &[u8],
    invoice_id: InvoiceId,
) -> Result<CreatedRecurringPayment, ApiError> {
    if status == 200 && body == format!("OK{invoice_id}").as_bytes() {
        return Ok(CreatedRecurringPayment { invoice_id });
    }
    if let Ok(problem) = serde_json::from_slice::<RecurringProblem>(body) {
        return Err(ApiError::RecurringRejected {
            status,
            problem: Box::new(problem),
        });
    }
    if status != 200 {
        return Err(ApiError::HttpStatus(status));
    }
    Err(ApiError::InvalidResponse(
        "recurring response does not acknowledge the requested InvoiceID",
    ))
}

#[cfg(test)]
#[path = "recurring_tests.rs"]
mod tests;
