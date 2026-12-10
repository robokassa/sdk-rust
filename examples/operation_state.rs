//! получение состояния боевой операции по номеру счёта магазина

use std::{env, error::Error};

use robokassa::{Client, Environment, HashAlgorithm, InvoiceId};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let client = Client::builder()
        .merchant_login(env::var("ROBOKASSA_LOGIN")?)
        .password1(env::var("ROBOKASSA_PASSWORD1")?)
        .password2(env::var("ROBOKASSA_PASSWORD2")?)
        .environment(Environment::Production)
        .hash_algorithm(HashAlgorithm::Sha256)
        .build()?;
    let invoice_id = InvoiceId::new(env::var("ROBOKASSA_INVOICE_ID")?.parse()?)?;
    let operation = client.get_operation_state(invoice_id).await?;
    println!(
        "{:?} ({})",
        operation.state.code,
        operation.state.code.code()
    );
    Ok(())
}
