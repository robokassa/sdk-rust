//! проверки платёжного Receipt и его участия в подписи
#![cfg(feature = "receipt")]

use robokassa::{
    Client, CustomParameters, Environment, HashAlgorithm, InvoiceId, PaymentRequest, receipts::*,
};
use rust_decimal::Decimal;
use std::{collections::BTreeMap, error::Error};

type TestResult = Result<(), Box<dyn Error>>;

fn client() -> Result<Client, robokassa::Error> {
    Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(Environment::Test)
        .hash_algorithm(HashAlgorithm::Md5)
        .sdk_marker(false)
        .build()
}

fn item(sum: &str) -> Result<PaymentReceiptItem, Box<dyn Error>> {
    Ok(PaymentReceiptItem::new(
        "Товар + &",
        Decimal::ONE,
        sum.parse()?,
        ReceiptTax::None,
    ))
}

#[test]
fn receipt_is_encoded_before_signing_and_again_in_form_body() -> TestResult {
    let mut custom = CustomParameters::new();
    custom.insert("Shp_order", "42")?;
    let request = PaymentRequest::new("100.00".parse()?)
        .invoice_id(InvoiceId::new(12)?)
        .custom_parameters(custom)
        .receipt(PaymentReceipt::new(vec![item("100.00")?]));
    let form = client()?.build_payment_form(&request)?;
    let fields: BTreeMap<_, _> = form.fields().iter().cloned().collect();
    assert_eq!(
        fields.get("SignatureValue").map(String::as_str),
        Some("27029de18569ac5f0b49652294aff4ba")
    );
    let receipt = fields.get("Receipt").ok_or("missing Receipt")?;
    assert!(receipt.starts_with("%7B%22items%22"));
    assert!(form.encoded_body().contains("Receipt=%257B%2522items%2522"));
    let parsed = form_urlencoded::parse(form.encoded_body().as_bytes())
        .into_owned()
        .collect::<BTreeMap<_, _>>();
    assert_eq!(parsed.get("Receipt"), Some(receipt));
    assert_eq!(
        client()?.build_payment_url(&request)?,
        format!("{}?{}", form.action(), form.encoded_body())
    );
    Ok(())
}

#[test]
fn holding_signs_receipt_then_true_then_password_and_custom_parameters() -> TestResult {
    let mut custom = CustomParameters::new();
    custom.insert("Shp_order", "42")?;
    let receipt = PaymentReceipt::new(vec![PaymentReceiptItem::new(
        "Товар",
        Decimal::ONE,
        100.into(),
        ReceiptTax::None,
    )]);
    let request = PaymentRequest::new("100".parse()?)
        .invoice_id(InvoiceId::new(678678)?)
        .step_by_step(true)
        .custom_parameters(custom)
        .receipt(receipt);
    for (algorithm, expected) in [
        (HashAlgorithm::Md5, "187b6885603c576c56a32c2c85fe72d6"),
        (
            HashAlgorithm::Ripemd160,
            "e55ab6979883ffe4856bcb89d935e87defba4bb3",
        ),
        (
            HashAlgorithm::Sha1,
            "501e758b93544757272b339409b0ae5ee88b6c78",
        ),
        (
            HashAlgorithm::Sha256,
            "5164c1d640e48ed9b64630b35eecd27db448a920e51ee94cecb392c411888998",
        ),
        (
            HashAlgorithm::Sha384,
            "ff45f37b9a9ccf9f3ff5c22f2ddbf9dd6a5090de1e0d569be19e65d97c2327658b3ba945ea09fd8b88e44853b0fdc66a",
        ),
        (
            HashAlgorithm::Sha512,
            "45c74aafb907e44062ad900af56a093ef226a1b24d739d8d92b5316910bc95a298c5c391b2d5b72b181a55820ae53ae0a375e1e451e1dfe4ec4cbab0ff350392",
        ),
    ] {
        let client = Client::builder()
            .merchant_login("Test1999")
            .password1("password_1")
            .password2("password_2")
            .environment(Environment::Production)
            .hash_algorithm(algorithm)
            .sdk_marker(false)
            .build()?;
        let form = client.build_payment_form(&request)?;
        let fields: BTreeMap<_, _> = form.fields().iter().cloned().collect();
        assert_eq!(fields.get("StepByStep").map(String::as_str), Some("true"));
        assert_eq!(
            fields.get("SignatureValue").map(String::as_str),
            Some(expected)
        );
        assert!(form.encoded_body().contains("Receipt=%257B%2522items%2522"));
        let disabled = request.clone().step_by_step(false);
        let ordinary = client.build_payment_form(&disabled)?;
        assert_ne!(form.fields(), ordinary.fields());
    }
    Ok(())
}

#[test]
fn recurring_mother_flag_preserves_receipt_custom_and_holding_signature_fields() -> TestResult {
    let mut custom = CustomParameters::new();
    custom.insert("Shp_order", "42")?;
    for held in [false, true] {
        let request = PaymentRequest::new("100".parse()?)
            .invoice_id(InvoiceId::new(12)?)
            .custom_parameters(custom.clone())
            .step_by_step(held)
            .receipt(PaymentReceipt::new(vec![item("100.00")?]));
        let ordinary = client()?.build_payment_form(&request)?;
        let recurring = client()?.build_payment_form(&request.recurring(true))?;
        let mut recurring: BTreeMap<_, _> = recurring.fields().iter().cloned().collect();
        assert_eq!(recurring.remove("Recurring").as_deref(), Some("true"));
        assert_eq!(recurring, ordinary.fields().iter().cloned().collect());
    }
    Ok(())
}

#[test]
fn numeric_payments_and_advance_can_cover_more_than_current_payment() -> TestResult {
    let mut receipt = PaymentReceipt::new(vec![item("550")?]);
    receipt.payments = vec![
        ReceiptPayment {
            payment_type: FiscalPaymentType::Cashless,
            sum: "500".parse()?,
        },
        ReceiptPayment {
            payment_type: FiscalPaymentType::Advance,
            sum: "50".parse()?,
        },
    ];
    let value = serde_json::to_value(&receipt)?;
    assert_eq!(value["payments"][0]["type"], 1);
    assert!(value["payments"][0]["type"].is_number());
    let request = PaymentRequest::new("500".parse()?).receipt(receipt);
    assert!(client()?.build_payment_form(&request).is_ok());
    Ok(())
}

#[test]
fn receipt_enum_names_match_payment_protocol() -> TestResult {
    let mut item = item("1")?;
    item.payment_method = Some(FiscalPaymentMethod::FullPrepayment);
    item.payment_object = Some(FiscalPaymentObject::NonOperatingGain);
    let value = serde_json::to_value(item)?;
    assert_eq!(value["payment_method"], "full_prepayment");
    assert_eq!(value["payment_object"], "non-operating_gain");
    assert_eq!(serde_json::to_value(ReceiptTax::Vat122)?, "vat122");
    Ok(())
}

#[test]
fn mismatched_totals_and_fractional_kopecks_are_rejected() -> TestResult {
    for sum in ["99.99", "100.001", "-1", "0"] {
        let request =
            PaymentRequest::new("100".parse()?).receipt(PaymentReceipt::new(vec![item(sum)?]));
        assert!(client()?.build_payment_form(&request).is_err(), "{sum}");
    }
    let mut receipt = PaymentReceipt::new(vec![item("100")?]);
    receipt.payments = vec![ReceiptPayment {
        payment_type: FiscalPaymentType::Cashless,
        sum: "99".parse()?,
    }];
    assert!(
        client()?
            .build_payment_form(&PaymentRequest::new("100".parse()?).receipt(receipt))
            .is_err()
    );
    Ok(())
}

#[test]
fn cost_times_quantity_is_exact_and_never_rounded() -> TestResult {
    let mut item = item("1")?;
    item.sum = None;
    item.cost = Some("0.10".parse()?);
    item.quantity = "3".parse()?;
    let request =
        PaymentRequest::new("0.30".parse()?).receipt(PaymentReceipt::new(vec![item.clone()]));
    assert!(client()?.build_payment_form(&request).is_ok());
    item.quantity = "0.33333".parse()?;
    let request = PaymentRequest::new("0.03".parse()?).receipt(PaymentReceipt::new(vec![item]));
    assert!(client()?.build_payment_form(&request).is_err());
    Ok(())
}

#[test]
fn invalid_items_and_empty_receipt_fail_locally() -> TestResult {
    let request = PaymentRequest::new("1".parse()?).receipt(PaymentReceipt::new(Vec::new()));
    assert!(client()?.build_payment_form(&request).is_err());
    let mut value = item("1")?;
    value.name = "я".repeat(129);
    assert!(
        client()?
            .build_payment_form(
                &PaymentRequest::new("1".parse()?).receipt(PaymentReceipt::new(vec![value]))
            )
            .is_err()
    );
    Ok(())
}

#[test]
fn deferred_fiscalization_flag_does_not_change_signature() -> TestResult {
    let request = PaymentRequest::new("1".parse()?).invoice_id(InvoiceId::new(12)?);
    let original = client()?.build_payment_form(&request)?;
    let changed = client()?.build_payment_form(&request.is_without_free_sale(true))?;
    let signature = |form: &robokassa::PaymentForm| {
        form.fields()
            .iter()
            .find(|(key, _)| key == "SignatureValue")
            .map(|(_, value)| value.clone())
    };
    assert_eq!(signature(&original), signature(&changed));
    assert!(
        changed
            .fields()
            .iter()
            .any(|(key, value)| key == "IsWithoutFreeSale" && value == "true")
    );
    Ok(())
}
