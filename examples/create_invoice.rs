//! создание тестового счёта через Invoice API

use std::{env, error::Error};

use robokassa::{Client, Environment, HashAlgorithm, InvoiceId, invoices::CreateInvoiceRequest};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let client = Client::builder()
        .merchant_login(env::var("ROBOKASSA_LOGIN")?)
        .password1(env::var("ROBOKASSA_TEST_PASSWORD1")?)
        .password2(env::var("ROBOKASSA_TEST_PASSWORD2")?)
        .environment(Environment::Test)
        .hash_algorithm(HashAlgorithm::Sha256)
        .build()?;
    let mut request = CreateInvoiceRequest::new("100.00".parse()?);
    request.invoice_id = Some(InvoiceId::new(1001)?);
    request.description = Some("Оплата заказа 1001".into());
    let invoice = client.create_invoice(&request).await?;
    println!("{}", invoice.url);
    Ok(())
}
