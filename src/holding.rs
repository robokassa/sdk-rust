use crate::receipts::PaymentReceipt;
use crate::{Amount, ApiError, Client, CustomParameters, Environment, Error, InvoiceId, signature};

const HOLD_ENDPOINT: &str = "https://auth.robokassa.ru/Merchant/Payment";

/// подтверждение списания по номеру счёта магазина
#[derive(Clone, Debug)]
#[must_use]
pub struct HoldConfirmRequest {
    invoice_id: InvoiceId,
    amount: Amount,
    receipt: Option<PaymentReceipt>,
}

impl HoldConfirmRequest {
    /// задаёт номер операции и сумму окончательного списания
    pub fn new(invoice_id: InvoiceId, amount: Amount) -> Self {
        Self {
            invoice_id,
            amount,
            receipt: None,
        }
    }

    /// добавляет обновлённый чек, состав корзины разрешено менять только в меньшую сторону
    pub fn receipt(mut self, receipt: PaymentReceipt) -> Self {
        self.receipt = Some(receipt);
        self
    }
}

/// отмена холда с передачей исходной суммы вне строки подписи
#[derive(Clone, Debug)]
pub struct HoldCancelRequest {
    invoice_id: InvoiceId,
    amount: Amount,
}

impl HoldCancelRequest {
    /// задаёт номер операции и исходную сумму холда
    pub fn new(invoice_id: InvoiceId, amount: Amount) -> Self {
        Self { invoice_id, amount }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Confirm,
    Cancel,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Self::Confirm => "Confirm",
            Self::Cancel => "Cancel",
        }
    }
}

impl Client {
    /// подтверждает холд, Ok означает принятие запроса, итог проверяется через OpStateExt
    ///
    /// доступно только в Production, автоматические повторы не выполняются
    pub async fn confirm_hold(&self, request: &HoldConfirmRequest) -> Result<(), ApiError> {
        self.confirm_hold_at(request, &format!("{HOLD_ENDPOINT}/Confirm"))
            .await
    }

    /// отменяет холд, Ok означает принятие запроса, итог проверяется через OpStateExt
    ///
    /// после отклонения или неопределённого ответа сначала запросите состояние операции
    pub async fn cancel_hold(&self, request: &HoldCancelRequest) -> Result<(), ApiError> {
        self.cancel_hold_at(request, &format!("{HOLD_ENDPOINT}/Cancel"))
            .await
    }

    async fn confirm_hold_at(
        &self,
        request: &HoldConfirmRequest,
        endpoint: &str,
    ) -> Result<(), ApiError> {
        self.hold_action_at(
            Action::Confirm,
            request.invoice_id,
            request.amount,
            request.receipt.as_ref(),
            endpoint,
        )
        .await
    }

    async fn cancel_hold_at(
        &self,
        request: &HoldCancelRequest,
        endpoint: &str,
    ) -> Result<(), ApiError> {
        self.hold_action_at(
            Action::Cancel,
            request.invoice_id,
            request.amount,
            None,
            endpoint,
        )
        .await
    }

    fn hold_form(
        &self,
        action: Action,
        invoice_id: InvoiceId,
        amount: Amount,
        receipt: Option<&PaymentReceipt>,
    ) -> Result<String, ApiError> {
        if self.environment != Environment::Production {
            return Err(Error::ProductionOnly("holding").into());
        }
        let amount_value = amount.payment_value()?;
        let invoice_id = invoice_id.to_string();
        let receipt = receipt
            .map(|receipt| receipt.encoded_value(amount))
            .transpose()?;
        let signed_amount = match action {
            Action::Confirm => amount_value.as_str(),
            Action::Cancel => "",
        };
        let mut fields = vec![self.merchant_login.as_str(), signed_amount, &invoice_id];
        fields.extend(receipt.as_deref());
        let digest = self
            .hash_algorithm
            .sign(&fields, &self.password1, &CustomParameters::new());
        let mut form = form_urlencoded::Serializer::new(String::new());
        form.append_pair("MerchantLogin", &self.merchant_login)
            .append_pair("InvoiceID", &invoice_id)
            .append_pair("OutSum", &amount_value)
            .append_pair("SignatureValue", &signature::hex(&digest));
        if let Some(receipt) = receipt {
            form.append_pair("Receipt", &receipt);
        }
        Ok(form.finish())
    }

    async fn hold_action_at(
        &self,
        action: Action,
        invoice_id: InvoiceId,
        amount: Amount,
        receipt: Option<&PaymentReceipt>,
        endpoint: &str,
    ) -> Result<(), ApiError> {
        let body = self.hold_form(action, invoice_id, amount, receipt)?;
        let request = self
            .http_client
            .post(endpoint)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .header(reqwest::header::ACCEPT, "application/json")
            .body(body);
        let response = self.execute_api_response(request).await?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(ApiError::HttpStatus(status));
        }
        let body = response
            .bytes()
            .await
            .map_err(|error| ApiError::Transport(error.without_url()))?;
        match serde_json::from_slice::<String>(&body)?.as_str() {
            "success: true" => Ok(()),
            "success: false" => Err(ApiError::HoldRejected {
                operation: action.name(),
                status,
            }),
            _ => Err(ApiError::InvalidResponse(
                "unexpected holding action response",
            )),
        }
    }
}

#[cfg(test)]
#[path = "holding_tests.rs"]
mod tests;
