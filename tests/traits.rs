//! контракты типов для использования клиента в многопоточном async-приложении

use robokassa::{Amount, Client, CustomParameters, Error, InvoiceId};

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn core_types_can_be_shared_between_threads() {
    assert_send_sync::<Client>();
    assert_send_sync::<Error>();
    assert_send_sync::<Amount>();
    assert_send_sync::<InvoiceId>();
    assert_send_sync::<CustomParameters>();
}

#[cfg(feature = "http")]
#[test]
fn network_futures_can_be_used_in_send_tasks() -> Result<(), Error> {
    fn assert_send<T: Send>(_: T) {}

    use robokassa::{
        ApiError, Environment, HashAlgorithm, invoices::CreateInvoiceRequest, sms::SmsRequest,
    };

    assert_send_sync::<ApiError>();
    let client = Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(Environment::Production)
        .hash_algorithm(HashAlgorithm::Sha256)
        .build()?;
    let invoice = CreateInvoiceRequest::new("1.00".parse()?);
    let sms = SmsRequest::new("79999999999", "Тест");
    assert_send(client.get_currencies(None));
    assert_send(client.create_invoice(&invoice));
    assert_send(client.send_sms(&sms));
    Ok(())
}
