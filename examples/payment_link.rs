//! сборка тестовой платёжной ссылки из переменных окружения

use std::{env, error::Error};

use robokassa::{Amount, Client, Culture, Environment, HashAlgorithm, InvoiceId, PaymentRequest};

fn main() -> Result<(), Box<dyn Error>> {
    let client = Client::builder()
        .merchant_login(env::var("ROBOKASSA_LOGIN")?)
        .password1(env::var("ROBOKASSA_TEST_PASSWORD1")?)
        .password2(env::var("ROBOKASSA_TEST_PASSWORD2")?)
        .environment(Environment::Test)
        .hash_algorithm(HashAlgorithm::Sha256)
        .build()?;

    let request = PaymentRequest::new("100.00".parse::<Amount>()?)
        .invoice_id(InvoiceId::new(1001)?)
        .description("Оплата заказа 1001")
        .culture(Culture::Ru);

    println!("{}", client.build_payment_url(&request)?);
    Ok(())
}
