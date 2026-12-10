//! проверка метки SDK по умолчанию, отключения и подписей платежей

use std::{collections::BTreeMap, error::Error as StdError};

use robokassa::{
    Client, ClientBuilder, CustomParameters, Environment, Error, HashAlgorithm, InvoiceId,
    PaymentRequest,
};

type TestResult = Result<(), Box<dyn StdError>>;

fn builder(algorithm: HashAlgorithm) -> ClientBuilder {
    Client::builder()
        .merchant_login("Test1999")
        .password1("password_1")
        .password2("password_2")
        .environment(Environment::Production)
        .hash_algorithm(algorithm)
}

fn fields(form: &robokassa::PaymentForm) -> BTreeMap<String, String> {
    form.fields().iter().cloned().collect()
}

#[test]
fn default_marker_is_signed_once_and_matches_independent_vectors_for_every_algorithm() -> TestResult
{
    for (algorithm, expected) in [
        (HashAlgorithm::Md5, "bed18568efbc8e6991d955a687ca48ab"),
        (
            HashAlgorithm::Ripemd160,
            "9af494e9ae8bef3ffd1fa6f4df70ed4f071c459c",
        ),
        (
            HashAlgorithm::Sha1,
            "134d6b35612a633a260c7cc823a65a9161296064",
        ),
        (
            HashAlgorithm::Sha256,
            "8c8928dec0f07b5989c7b1312431fb11dc65065b9b580239d78863898c68729e",
        ),
        (
            HashAlgorithm::Sha384,
            "103a724bebb3301681e8817fb75d4376f580e0ed6b2a97f0b4a705c13110ccb0889505560cf06e76e029daea73a56cb6",
        ),
        (
            HashAlgorithm::Sha512,
            "7761375c9a281314ccd197ce59ac8415a3d4e2721e255cf7b09e6beb3b8e5e23c35f010e75a8ed921167e239efd18097a7d127161cd6a7d3e9ed6dc4042e9df2",
        ),
    ] {
        let marked = builder(algorithm).build()?;
        let explicit = builder(algorithm).sdk_marker(true).build()?;
        let unmarked = builder(algorithm).sdk_marker(false).build()?;
        let request = PaymentRequest::new("100".parse()?).invoice_id(InvoiceId::new(678678)?);
        let form = marked.clone().build_payment_form(&request)?;
        assert_eq!(
            form.encoded_body(),
            explicit.build_payment_form(&request)?.encoded_body()
        );
        let form_fields = fields(&form);
        assert_eq!(
            form_fields.get("Shp_sdk").map(String::as_str),
            Some("sdk_rust")
        );
        assert_eq!(
            form_fields.get("SignatureValue").map(String::as_str),
            Some(expected)
        );
        assert_eq!(
            form.fields()
                .iter()
                .filter(|(name, _)| name == "Shp_sdk")
                .count(),
            1
        );
        let mut manual = CustomParameters::new();
        manual.insert("Shp_sdk", "sdk_rust")?;
        let manual = request.clone().custom_parameters(manual);
        assert_eq!(
            form.encoded_body(),
            unmarked.build_payment_form(&manual)?.encoded_body()
        );
        assert_eq!(
            form.encoded_body(),
            marked.build_payment_form(&manual)?.encoded_body()
        );
        assert!(!fields(&unmarked.build_payment_form(&request)?).contains_key("Shp_sdk"));
    }
    Ok(())
}

#[test]
fn marker_can_be_disabled_and_never_overwrites_application_data() -> TestResult {
    let unmarked = builder(HashAlgorithm::Sha256).sdk_marker(false).build()?;
    let disabled = builder(HashAlgorithm::Sha256)
        .sdk_marker(true)
        .sdk_marker(false)
        .build()?;
    let marked = builder(HashAlgorithm::Sha256).build()?;
    let mut custom = CustomParameters::new();
    custom.insert("Shp_sdk", "my-integration")?;
    let request = PaymentRequest::new("100".parse()?).custom_parameters(custom);
    assert_eq!(
        unmarked.build_payment_form(&request)?.encoded_body(),
        disabled.build_payment_form(&request)?.encoded_body()
    );
    assert_eq!(
        fields(&unmarked.build_payment_form(&request)?)
            .get("Shp_sdk")
            .map(String::as_str),
        Some("my-integration")
    );
    assert!(matches!(
        marked.build_payment_form(&request),
        Err(Error::InvalidParameter(_))
    ));
    Ok(())
}

#[test]
fn result_verification_accepts_legacy_callbacks_and_authenticates_the_marker_when_present()
-> TestResult {
    let marked = builder(HashAlgorithm::Md5).build()?;
    let legacy = b"OutSum=100.000000&InvId=450009&SignatureValue=1abad979ee03e586478f578b5e37f180";
    assert!(marked.verify_result(legacy).is_ok());
    let callback = "OutSum=100.000000&InvId=450009&Shp_sdk=sdk_rust&SignatureValue=8eebbf63943e273a2426bbcef4c849c6";
    for client in [
        marked,
        builder(HashAlgorithm::Md5).sdk_marker(false).build()?,
    ] {
        let result = client.verify_result(callback.as_bytes())?;
        assert_eq!(result.custom_parameters().get("Shp_sdk"), Some("sdk_rust"));
        assert_eq!(result.acknowledgement(), "OK450009");
        assert!(matches!(
            client.verify_result(callback.replace("sdk_rust", "sdk_other").as_bytes()),
            Err(Error::InvalidSignature)
        ));
    }
    Ok(())
}
