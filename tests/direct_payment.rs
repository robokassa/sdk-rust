//! проверка обоих режимов DirectPayment, подписей и строгого состава параметров
#![cfg(feature = "http")]

use robokassa::{
    Client, Culture, Environment, Error, HashAlgorithm, InvoiceId,
    direct_payment::{
        DirectPaymentMethod as Method, DirectPaymentParameters, DirectPaymentRequest,
    },
    receipts::{PaymentReceipt, PaymentReceiptItem, ReceiptTax},
};
use std::{collections::BTreeMap, error::Error as StdError};

type TestResult = Result<(), Box<dyn StdError>>;
const ENDPOINT: &str = "https://auth.robokassa.ru/Merchant/Payment/DirectPayment";

fn client(
    algorithm: HashAlgorithm,
    environment: Environment,
    sdk_marker: bool,
) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("Test1999")
        .password1("password_1")
        .password2("not-for-direct")
        .environment(environment)
        .hash_algorithm(algorithm)
        .sdk_marker(sdk_marker)
        .build()
}

fn parameters(method: Method) -> Result<DirectPaymentParameters, Error> {
    Ok(DirectPaymentParameters::new("100".parse()?, method)
        .invoice_id(InvoiceId::new(678678)?)
        .email("buyer@example.com"))
}

fn fields(form: &robokassa::PaymentForm) -> BTreeMap<String, String> {
    form.fields().iter().cloned().collect()
}

#[test]
fn signatures_match_independent_vectors_with_and_without_receipt_for_all_algorithms() -> TestResult
{
    for (algorithm, plain, receipt_digest) in [
        (
            HashAlgorithm::Md5,
            "c5adfa46ee893917da42e108b26bed8b",
            "0d3f04b405e6d65ee8695c6fdf1bb88e",
        ),
        (
            HashAlgorithm::Ripemd160,
            "bf049218b50ad4b21ba64d3522e761eaf665ced5",
            "f7729fe85eef055bb3e1d58f995c9d5be7b5bdfd",
        ),
        (
            HashAlgorithm::Sha1,
            "d0e6537349337df0431b67d7a3ce1761d4378884",
            "38d1e323da1ed7ff20804732c4e4c6499f1f7469",
        ),
        (
            HashAlgorithm::Sha256,
            "95c16991737afe1aad800f10dd3873ab4c31af37ecc3b10a08e91268a6a517f6",
            "34ef8633fc47c577b13119a5a91702c1df789e479793d82d584170921d957608",
        ),
        (
            HashAlgorithm::Sha384,
            "1651c70acc48598509ede822d2e3fdf363334f693885292cffd821ba8779149a06ec58b34ec6558172dc20292093b466",
            "82688d130f2cd2f2365a19c64adf19280ef205739acb69e9215b4dc9d14a25012247e0b614ad2663d7e2032850bb215d",
        ),
        (
            HashAlgorithm::Sha512,
            "746b67bee45942859649e80453a99d3ff6a297e2aca105d94b1651ed2f7fa285c15ec9c70f6ec4d374e0e2b2bbee0f6de37f857dbf9cac0eac5a3f6c1d87bdc4",
            "4bd6c2fd063f4cb30ab58d667dadf08719b24ea1558263b1657f72e8778a05619ea19309ecb07c9f48e8472749454283e7f8a9e98329857b8df7354b094c7a5a",
        ),
    ] {
        let client = client(algorithm, Environment::Production, true)?;
        let receipt = PaymentReceipt::new(vec![PaymentReceiptItem::new(
            "Товар",
            1.into(),
            100.into(),
            ReceiptTax::None,
        )]);
        for (parameters, expected) in [
            (parameters(Method::Sbp)?, plain),
            (parameters(Method::Sbp)?.receipt(receipt), receipt_digest),
        ] {
            let form =
                client.build_direct_payment_form(&DirectPaymentRequest::signed(parameters))?;
            assert_eq!(
                fields(&form).get("SignatureValue").map(String::as_str),
                Some(expected)
            );
            assert!(!fields(&form).contains_key("Shp_sdk"));
        }
    }
    Ok(())
}

#[test]
fn get_and_post_share_the_endpoint_exact_field_names_and_receipt_transport_encoding() -> TestResult
{
    let client = client(HashAlgorithm::Sha256, Environment::Production, true)?;
    let receipt = PaymentReceipt::new(vec![PaymentReceiptItem::new(
        "Товар",
        1.into(),
        100.into(),
        ReceiptTax::None,
    )]);
    let request = DirectPaymentRequest::signed(
        parameters(Method::Sbp)?
            .description("Заказ + &")
            .culture(Culture::En)
            .receipt(receipt),
    );
    let form = client.build_direct_payment_form(&request)?;
    assert_eq!(form.action(), ENDPOINT);
    assert_eq!(
        client.build_direct_payment_url(&request)?,
        format!("{}?{}", form.action(), form.encoded_body())
    );
    assert!(form.encoded_body().contains("Receipt=%257B%2522items%2522"));
    let parsed: BTreeMap<_, _> = form_urlencoded::parse(form.encoded_body().as_bytes())
        .into_owned()
        .collect();
    assert_eq!(parsed, fields(&form));
    assert_eq!(parsed.len(), 9);
    assert_eq!(parsed.get("InvoiceID").map(String::as_str), Some("678678"));
    assert_eq!(parsed.get("IncCurrLabel").map(String::as_str), Some("SBP"));
    assert_eq!(
        parsed.get("Description").map(String::as_str),
        Some("Заказ + &")
    );
    for unsupported in [
        "Shp_sdk",
        "IsTest",
        "InvId",
        "invoice",
        "Recurring",
        "Token",
        "ResultUrl2",
    ] {
        assert!(!parsed.contains_key(unsupported));
    }
    Ok(())
}

#[test]
fn every_documented_method_has_its_exact_alias_and_email_is_required_except_for_podeli()
-> TestResult {
    let client = client(HashAlgorithm::Md5, Environment::Production, false)?;
    for (method, alias) in [
        (Method::Sbp, "SBP"),
        (Method::SberPay, "SberPay"),
        (Method::Podeli, "Podeli"),
        (Method::Otp, "OTP"),
        (Method::YandexPaySplit, "YandexPaySplit"),
        (Method::Mokka, "Mokka"),
    ] {
        assert_eq!(method.as_str(), alias);
        let bare =
            DirectPaymentRequest::signed(DirectPaymentParameters::new("100".parse()?, method));
        assert_eq!(
            client.build_direct_payment_form(&bare).is_ok(),
            method == Method::Podeli
        );
        let valid = DirectPaymentRequest::signed(parameters(method)?);
        assert_eq!(
            fields(&client.build_direct_payment_form(&valid)?)
                .get("IncCurrLabel")
                .map(String::as_str),
            Some(alias)
        );
        let empty = DirectPaymentRequest::signed(parameters(method)?.email("  "));
        assert!(matches!(
            client.build_direct_payment_form(&empty),
            Err(Error::MissingField("Email"))
        ));
    }
    Ok(())
}

#[test]
fn invoice_mode_extracts_the_encoded_id_from_url_and_sends_only_two_parameters() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production, true)?;
    let url = "https://auth.robokassa.ru/merchant/Invoice/AbCdEfGhIjKlMnOpQrStUv?extra=1#fragment"
        .parse()?;
    let request = DirectPaymentRequest::from_invoice_url(&url, Method::Sbp)?;
    let form = client.build_direct_payment_form(&request)?;
    let actual = fields(&form);
    assert_eq!(actual.len(), 2);
    assert_eq!(
        actual.get("invoice").map(String::as_str),
        Some("AbCdEfGhIjKlMnOpQrStUv")
    );
    assert_eq!(actual.get("IncCurrLabel").map(String::as_str), Some("SBP"));
    assert_eq!(
        client.build_direct_payment_url(&request)?,
        format!("{ENDPOINT}?invoice=AbCdEfGhIjKlMnOpQrStUv&IncCurrLabel=SBP")
    );
    assert!(!form.encoded_body().contains("password_"));
    Ok(())
}

#[test]
fn invoice_tokens_are_decoded_once_and_do_not_leak_into_other_query_parameters() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production, false)?;
    let url =
        "https://auth.robokassa.ru/merchant/Invoice/Ab%2B%2F%26%D1%82%D0%B5%D1%81%D1%82".parse()?;
    let request = DirectPaymentRequest::from_invoice_url(&url, Method::Podeli)?;
    let form = client.build_direct_payment_form(&request)?;
    let parsed: BTreeMap<_, _> = form_urlencoded::parse(form.encoded_body().as_bytes())
        .into_owned()
        .collect();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed.get("invoice").map(String::as_str), Some("Ab+/&тест"));
    for empty in ["", " ", "\r\n"] {
        assert!(DirectPaymentRequest::from_invoice_token(empty, Method::Sbp).is_err());
    }
    for url in [
        "https://auth.robokassa.ru/",
        "https://auth.robokassa.ru/merchant/Invoice/",
        "mailto:buyer@example.com",
    ] {
        assert!(DirectPaymentRequest::from_invoice_url(&url.parse()?, Method::Sbp).is_err());
    }
    Ok(())
}

#[test]
fn signed_amount_description_receipt_and_environment_are_validated_without_network() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production, false)?;
    let fractional = DirectPaymentRequest::signed(DirectPaymentParameters::new(
        "1.001".parse()?,
        Method::Podeli,
    ));
    assert!(matches!(
        client.build_direct_payment_form(&fractional),
        Err(Error::InvalidPaymentPrecision)
    ));
    let long = DirectPaymentRequest::signed(parameters(Method::Sbp)?.description("я".repeat(101)));
    assert!(matches!(
        client.build_direct_payment_form(&long),
        Err(Error::DescriptionTooLong)
    ));
    let valid = DirectPaymentRequest::signed(parameters(Method::Sbp)?.description("я".repeat(100)));
    assert!(client.build_direct_payment_form(&valid).is_ok());
    let empty =
        DirectPaymentRequest::signed(parameters(Method::Sbp)?.receipt(PaymentReceipt::new(vec![])));
    assert!(client.build_direct_payment_form(&empty).is_err());
    let test_client = self::client(HashAlgorithm::Sha256, Environment::Test, false)?;
    for request in [
        valid,
        DirectPaymentRequest::from_invoice_token("encoded-invoice", Method::Sbp)?,
    ] {
        assert!(matches!(
            test_client.build_direct_payment_form(&request),
            Err(Error::ProductionOnly("DirectPayment"))
        ));
        assert!(matches!(
            test_client.build_direct_payment_url(&request),
            Err(Error::ProductionOnly("DirectPayment"))
        ));
    }
    Ok(())
}

#[test]
fn omitted_invoice_id_retains_signature_slot_and_sdk_marker_does_not_change_direct_contract()
-> TestResult {
    let plain = client(HashAlgorithm::Sha256, Environment::Production, false)?;
    let marked = client(HashAlgorithm::Sha256, Environment::Production, true)?;
    let request =
        DirectPaymentRequest::signed(DirectPaymentParameters::new("100".parse()?, Method::Podeli));
    let form = plain.build_direct_payment_form(&request)?;
    assert_eq!(
        form.encoded_body(),
        marked.build_direct_payment_form(&request)?.encoded_body()
    );
    assert!(!fields(&form).contains_key("InvoiceID"));
    assert!(!fields(&form).contains_key("Receipt"));
    assert_eq!(fields(&form).len(), 4);
    assert_eq!(
        fields(&form).get("SignatureValue").map(String::as_str),
        Some("52a71f401a6280e7721aadca1fbce2d44df6dd2fa4739258f19477498aca1721")
    );
    Ok(())
}
