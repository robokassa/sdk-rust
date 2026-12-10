use std::collections::BTreeMap;

use crate::{Amount, Client, CustomParameters, Environment, Error, InvoiceId};

/// данные ResultURL после успешной проверки подписи
///
/// перед зачислением оплаты приложение должно сопоставить сумму, номер и
/// пользовательские параметры с сохранённым заказом и обеспечить идемпотентность
#[derive(Clone, Debug)]
pub struct VerifiedPayment {
    fields: VerifiedFields,
}

/// подписанные данные возврата на SuccessURL, не подтверждение оплаты
#[derive(Clone, Debug)]
pub struct VerifiedSuccessRedirect {
    fields: VerifiedFields,
}

#[derive(Clone, Debug)]
struct VerifiedFields {
    amount: Amount,
    raw_amount: String,
    invoice_id: InvoiceId,
    raw_invoice_id: String,
    custom_parameters: CustomParameters,
    environment: Environment,
}

impl VerifiedPayment {
    /// возвращает точную сумму для сравнения с заказом
    pub fn amount(&self) -> Amount {
        self.fields.amount
    }

    /// возвращает сумму в исходном формате, использованном для проверки подписи
    pub fn raw_amount(&self) -> &str {
        &self.fields.raw_amount
    }

    /// возвращает номер счёта магазина
    pub fn invoice_id(&self) -> InvoiceId {
        self.fields.invoice_id
    }

    /// возвращает пользовательские параметры, включённые в подпись
    pub fn custom_parameters(&self) -> &CustomParameters {
        &self.fields.custom_parameters
    }

    /// возвращает режим клиента, паролем которого проверена подпись
    ///
    /// режим не является подписанным полем уведомления, для режимов нужны разные пароли
    pub fn environment(&self) -> Environment {
        self.fields.environment
    }

    /// формирует ответ Robokassa после сохранения оплаты приложением
    ///
    /// возвращайте его только после проверки заказа и успешного сохранения результата
    pub fn acknowledgement(&self) -> String {
        format!("OK{}", self.fields.raw_invoice_id)
    }
}

impl VerifiedSuccessRedirect {
    /// возвращает точную сумму из подписанных данных возврата
    pub fn amount(&self) -> Amount {
        self.fields.amount
    }

    /// возвращает исходную строку суммы, использованную для проверки подписи
    pub fn raw_amount(&self) -> &str {
        &self.fields.raw_amount
    }

    /// возвращает номер счёта магазина
    pub fn invoice_id(&self) -> InvoiceId {
        self.fields.invoice_id
    }

    /// возвращает пользовательские параметры, включённые в подпись
    pub fn custom_parameters(&self) -> &CustomParameters {
        &self.fields.custom_parameters
    }

    /// возвращает режим клиента, паролем которого проверена подпись
    ///
    /// режим не подписан, для тестового и рабочего режимов нужны разные пароли
    pub fn environment(&self) -> Environment {
        self.fields.environment
    }
}

impl Client {
    /// проверяет ResultURL из исходного query string или form-urlencoded тела
    ///
    /// входные байты должны быть в UTF-8, предварительно декодировать их не нужно
    /// возвращает ошибку при некорректном формате, повторяющихся параметрах или подписи
    /// поля Fee, EMail, PaymentMethod и IncCurrLabel не подписаны и не выдаются как проверенные
    pub fn verify_result(&self, form: &[u8]) -> Result<VerifiedPayment, Error> {
        Ok(VerifiedPayment {
            fields: self.verify_return_fields(form, &self.password2)?,
        })
    }

    /// проверяет SuccessURL из исходного query string или form-urlencoded тела паролем №1
    ///
    /// передавайте исходные байты UTF-8 без предварительного декодирования
    /// Culture не подписан и не возвращается как проверенное поле
    /// статус оплаты подтверждайте через ResultURL, ResultURL2 или запрос состояния
    pub fn verify_success(&self, form: &[u8]) -> Result<VerifiedSuccessRedirect, Error> {
        Ok(VerifiedSuccessRedirect {
            fields: self.verify_return_fields(form, &self.password1)?,
        })
    }

    fn verify_return_fields(&self, form: &[u8], password: &str) -> Result<VerifiedFields, Error> {
        validate_form(form)?;
        let mut fields = BTreeMap::new();
        for (name, value) in form_urlencoded::parse(form) {
            if fields
                .insert(name.into_owned(), value.into_owned())
                .is_some()
            {
                return Err(Error::DuplicateParameter);
            }
        }
        let required = |key| {
            fields
                .get(key)
                .filter(|v| !v.is_empty())
                .map(String::as_str)
                .ok_or(Error::MissingField(key))
        };
        let raw_amount = required("OutSum")?;
        let raw_invoice_id = required("InvId")?;
        let signature = required("SignatureValue")?;
        let mut custom = CustomParameters::new();
        for (name, value) in &fields {
            if name.starts_with("Shp_") {
                custom.insert(name.clone(), value.clone())?;
            }
        }
        let expected = self
            .hash_algorithm
            .sign(&[raw_amount, raw_invoice_id], password, &custom);
        self.hash_algorithm.verify(&expected, signature)?;
        let amount = raw_amount.parse()?;
        if !raw_invoice_id.bytes().all(|c| c.is_ascii_digit()) {
            return Err(Error::InvalidInvoiceId);
        }
        let invoice_id = InvoiceId::new(
            raw_invoice_id
                .parse()
                .map_err(|_| Error::InvalidInvoiceId)?,
        )?;
        Ok(VerifiedFields {
            amount,
            raw_amount: raw_amount.to_owned(),
            invoice_id,
            raw_invoice_id: raw_invoice_id.to_owned(),
            custom_parameters: custom,
            environment: self.environment,
        })
    }
}

fn validate_form(form: &[u8]) -> Result<(), Error> {
    for (i, byte) in form.iter().enumerate() {
        if *byte == b'%'
            && !form
                .get(i + 1..i + 3)
                .is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit))
        {
            return Err(Error::InvalidFormEncoding);
        }
    }
    percent_encoding::percent_decode(form)
        .decode_utf8()
        .map_err(|_| Error::InvalidFormEncoding)?;
    Ok(())
}
