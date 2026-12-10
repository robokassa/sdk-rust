//! проверки платёжного протокола по независимым эталонным подписям

use std::{collections::BTreeMap, error::Error as StdError};

use robokassa::{
    Amount, Client, Culture, CustomParameters, Environment, Error, HashAlgorithm, InvoiceId,
    PaymentRequest,
};

type TestResult = Result<(), Box<dyn StdError>>;

fn client(algorithm: HashAlgorithm, environment: Environment) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("Test1999")
        .password1("password_1")
        .password2("password_2")
        .environment(environment)
        .hash_algorithm(algorithm)
        .sdk_marker(false)
        .build()
}

fn fields(url: &str) -> Result<BTreeMap<String, String>, Box<dyn StdError>> {
    let (_, query) = url.split_once('?').ok_or("query missing")?;
    Ok(form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect())
}

const VECTORS: &[(HashAlgorithm, &str, &str)] = &[
    (
        HashAlgorithm::Md5,
        "c5adfa46ee893917da42e108b26bed8b",
        "1abad979ee03e586478f578b5e37f180",
    ),
    (
        HashAlgorithm::Ripemd160,
        "bf049218b50ad4b21ba64d3522e761eaf665ced5",
        "2c9d5d272835d094d207aae0cd856c481b7ec86c",
    ),
    (
        HashAlgorithm::Sha1,
        "d0e6537349337df0431b67d7a3ce1761d4378884",
        "dd5b35225b22f1c167810fa6c120d06119ecfc33",
    ),
    (
        HashAlgorithm::Sha256,
        "95c16991737afe1aad800f10dd3873ab4c31af37ecc3b10a08e91268a6a517f6",
        "0b55da349dec0595b5971c5c0a12ccfa72d833b7753d180fd2a436590f97a70f",
    ),
    (
        HashAlgorithm::Sha384,
        "1651c70acc48598509ede822d2e3fdf363334f693885292cffd821ba8779149a06ec58b34ec6558172dc20292093b466",
        "ecd2c9e3b4b9fe25d7287f3aad4653d040a766b66dbbc906fa683fc79c4058e23982e188cab5584b831e00ef89814594",
    ),
    (
        HashAlgorithm::Sha512,
        "746b67bee45942859649e80453a99d3ff6a297e2aca105d94b1651ed2f7fa285c15ec9c70f6ec4d374e0e2b2bbee0f6de37f857dbf9cac0eac5a3f6c1d87bdc4",
        "88692543f7d447d2f7d7632b6cf4c16feed9ee69e8baf51fab4f58a0f982fc3f1b089e05e29dd9ab703b15df6ab303fcf55b1b4ecca28046734d76cdd9b2af50",
    ),
];

#[test]
fn payment_signatures_match_independent_vectors() -> TestResult {
    let request = PaymentRequest::new("100".parse()?).invoice_id(InvoiceId::new(678678)?);
    for (algorithm, expected, _) in VECTORS {
        let url = client(*algorithm, Environment::Test)?.build_payment_url(&request)?;
        let query = fields(&url)?;
        assert_eq!(
            query.get("SignatureValue").map(String::as_str),
            Some(*expected),
            "{algorithm:?}"
        );
        assert_eq!(query.get("OutSum").map(String::as_str), Some("100.00"));
        assert_eq!(query.get("IsTest").map(String::as_str), Some("1"));
        assert!(!url.contains("password_1"));
        assert!(!url.contains("password_2"));
    }
    Ok(())
}

#[test]
fn recurring_mother_flag_is_opt_in_and_does_not_change_payment_signature() -> TestResult {
    for (algorithm, expected, _) in VECTORS {
        for environment in [Environment::Test, Environment::Production] {
            let client = client(*algorithm, environment)?;
            let request = PaymentRequest::new("100".parse()?).invoice_id(InvoiceId::new(678678)?);
            let ordinary = client.build_payment_form(&request)?.encoded_body();
            let recurring = request.recurring(true);
            let parsed = fields(&client.build_payment_url(&recurring)?)?;
            assert_eq!(parsed.get("Recurring").map(String::as_str), Some("true"));
            assert_eq!(
                parsed.get("SignatureValue").map(String::as_str),
                Some(*expected)
            );
            assert!(!parsed.contains_key("PreviousInvoiceID"));
            let disabled = recurring.recurring(false);
            assert_eq!(
                client.build_payment_form(&disabled)?.encoded_body(),
                ordinary
            );
        }
    }
    Ok(())
}

#[test]
fn holding_signatures_include_true_before_password_and_custom_parameters() -> TestResult {
    let mut custom = CustomParameters::new();
    custom.insert("Shp_order", "42")?;
    let request = PaymentRequest::new("100".parse()?)
        .invoice_id(InvoiceId::new(678678)?)
        .step_by_step(true)
        .custom_parameters(custom);
    for (algorithm, expected) in [
        (HashAlgorithm::Md5, "a30cee57278db82890bcdb4e8c6f9b87"),
        (
            HashAlgorithm::Ripemd160,
            "eb9871356bdcc07982dd73bb6bf045e954a9f2df",
        ),
        (
            HashAlgorithm::Sha1,
            "6116412ee67e6e126d0b39119a032b42a743b680",
        ),
        (
            HashAlgorithm::Sha256,
            "9a2daf86a53432bb9a36608dde9e327f5ccb4f1986395147c365820148310242",
        ),
        (
            HashAlgorithm::Sha384,
            "d31cf5b743cc77d4cf246be2ad7a9bd3ce7e176c6e1b1e62ae98f28f5a63fd58f0620123c0a4379a4b23096162504131",
        ),
        (
            HashAlgorithm::Sha512,
            "d98403a4158573f0b30bc06266400ccce0c187cc41a944eb1f7383966efdf1cc98e62774197b887a9be6079d21858b95444e465686111043cac923e03df0d016",
        ),
    ] {
        for environment in [Environment::Test, Environment::Production] {
            let client = client(algorithm, environment)?;
            let form = client.build_payment_form(&request)?;
            let parsed: BTreeMap<_, _> = form_urlencoded::parse(form.encoded_body().as_bytes())
                .into_owned()
                .collect();
            assert_eq!(parsed.get("StepByStep").map(String::as_str), Some("true"));
            assert_eq!(
                parsed.get("SignatureValue").map(String::as_str),
                Some(expected)
            );
            assert_eq!(fields(&client.build_payment_url(&request)?)?, parsed);
        }
    }
    Ok(())
}

#[test]
fn disabling_holding_restores_the_original_payment_form_and_signature() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for id in [None, Some(InvoiceId::new(678678)?)] {
        let mut request = PaymentRequest::new("100".parse()?);
        if let Some(id) = id {
            request = request.invoice_id(id);
        }
        let ordinary = client.build_payment_form(&request)?.encoded_body();
        let disabled = request.step_by_step(true).step_by_step(false);
        assert_eq!(
            client.build_payment_form(&disabled)?.encoded_body(),
            ordinary
        );
        assert!(!ordinary.contains("StepByStep"));
    }
    Ok(())
}

#[test]
fn result_signatures_match_independent_vectors_in_both_hex_cases() -> TestResult {
    for (algorithm, _, signature) in VECTORS {
        for signature in [signature.to_string(), signature.to_uppercase()] {
            let body = format!("OutSum=100.000000&InvId=450009&SignatureValue={signature}");
            let result = client(*algorithm, Environment::Test)?.verify_result(body.as_bytes())?;
            assert_eq!(result.amount(), "100.00".parse()?);
            assert_eq!(result.raw_amount(), "100.000000");
            assert_eq!(result.invoice_id().get(), 450009);
            assert_eq!(result.acknowledgement(), "OK450009");
            assert_eq!(result.environment(), Environment::Test);
        }
    }
    Ok(())
}

#[test]
fn result_does_not_normalize_signed_amount_or_invoice_id() -> TestResult {
    let client = client(HashAlgorithm::Md5, Environment::Production)?;
    let body = b"OutSum=100.000000&InvId=00012&SignatureValue=29236f4aabc598c2348a7d4dc9305563";
    let payment = client.verify_result(body)?;
    assert_eq!(payment.invoice_id().get(), 12);
    assert_eq!(payment.acknowledgement(), "OK00012");
    let changed = b"OutSum=100.00&InvId=00012&SignatureValue=29236f4aabc598c2348a7d4dc9305563";
    assert!(matches!(
        client.verify_result(changed),
        Err(Error::InvalidSignature)
    ));
    Ok(())
}

#[test]
fn result_preserves_fractional_precision() -> TestResult {
    let payment = client(HashAlgorithm::Md5, Environment::Production)?.verify_result(
        b"OutSum=100.000001&InvId=450009&SignatureValue=b21f2be40acc1c503985f20690c115be",
    )?;
    assert_eq!(payment.amount().to_string(), "100.000001");
    Ok(())
}

#[test]
fn tampered_result_is_rejected_for_all_algorithms() -> TestResult {
    for (algorithm, _, signature) in VECTORS {
        let body = format!("OutSum=101.000000&InvId=450009&SignatureValue={signature}");
        assert!(matches!(
            client(*algorithm, Environment::Test)?.verify_result(body.as_bytes()),
            Err(Error::InvalidSignature)
        ));
        let body = format!("OutSum=100.000000&InvId=450010&SignatureValue={signature}");
        assert!(matches!(
            client(*algorithm, Environment::Test)?.verify_result(body.as_bytes()),
            Err(Error::InvalidSignature)
        ));
    }
    Ok(())
}

#[test]
fn custom_parameters_are_sorted_and_encoded_once() -> TestResult {
    let client = Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(Environment::Test)
        .hash_algorithm(HashAlgorithm::Md5)
        .sdk_marker(false)
        .build()?;
    let mut custom = CustomParameters::new();
    custom.insert("Shp_z", "last")?;
    custom.insert("Shp_a", "заказ + &")?;
    let request = PaymentRequest::new("100".parse()?)
        .invoice_id(InvoiceId::new(12)?)
        .custom_parameters(custom)
        .description("Заказ & №12 + доставка")
        .email("buyer+tag@example.com")
        .culture(Culture::Ru)
        .payment_methods(["BankCard", "SBP"]);
    let url = client.build_payment_url(&request)?;
    let query = fields(&url)?;
    assert_eq!(
        query.get("SignatureValue").map(String::as_str),
        Some("3e34af1e017d3b9251265eac7d164ddd")
    );
    assert_eq!(query.get("Shp_a").map(String::as_str), Some("заказ + &"));
    assert_eq!(
        query.get("Description").map(String::as_str),
        Some("Заказ & №12 + доставка")
    );
    assert_eq!(
        query.get("Email").map(String::as_str),
        Some("buyer+tag@example.com")
    );
    let (_, query_string) = url.split_once('?').ok_or("query missing")?;
    let methods: Vec<_> = form_urlencoded::parse(query_string.as_bytes())
        .filter(|(k, _)| k == "PaymentMethods")
        .map(|(_, v)| v.into_owned())
        .collect();
    assert_eq!(methods, ["BankCard", "SBP"]);
    Ok(())
}

#[test]
fn custom_result_parameters_are_verified_before_being_returned() -> TestResult {
    let client = client(HashAlgorithm::Md5, Environment::Test)?;
    let body = "OutSum=100.000000&InvId=450009&Shp_z=last&Shp_a=%D0%B7%D0%B0%D0%BA%D0%B0%D0%B7+%2B+%26&SignatureValue=a3b04e0d462bc6e129b2a35c6af9d68f";
    let result = client.verify_result(body.as_bytes())?;
    assert_eq!(result.custom_parameters().get("Shp_a"), Some("заказ + &"));
    let changed = body.replace("Shp_z=last", "Shp_z=other");
    assert!(matches!(
        client.verify_result(changed.as_bytes()),
        Err(Error::InvalidSignature)
    ));
    let missing = body.replace("&Shp_z=last", "");
    assert!(matches!(
        client.verify_result(missing.as_bytes()),
        Err(Error::InvalidSignature)
    ));
    let case = body.replace("Shp_z", "Shp_Z");
    assert!(matches!(
        client.verify_result(case.as_bytes()),
        Err(Error::InvalidSignature)
    ));
    Ok(())
}

#[test]
fn omitted_invoice_id_leaves_empty_signature_slot() -> TestResult {
    let client = Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(Environment::Production)
        .hash_algorithm(HashAlgorithm::Md5)
        .sdk_marker(false)
        .build()?;
    let query = fields(&client.build_payment_url(&PaymentRequest::new("100".parse()?))?)?;
    assert!(!query.contains_key("InvId"));
    assert!(!query.contains_key("IsTest"));
    assert_eq!(
        query.get("SignatureValue").map(String::as_str),
        Some("f269c85a0fce9f4c3d68c30398dfdcd1")
    );
    Ok(())
}

#[test]
fn amounts_are_exact_and_do_not_accept_ambiguous_formats() -> TestResult {
    assert_eq!(Amount::from_minor_units(1)?, "0.01".parse()?);
    assert_eq!(Amount::from_minor_units(10010)?, "100.10".parse()?);
    assert_eq!("0.10".parse::<Amount>()?.to_string(), "0.10");
    assert_eq!("100.000000".parse::<Amount>()?, "100".parse()?);
    for invalid in [
        "",
        "0",
        "0.000000",
        "-1",
        "+1",
        ".1",
        "1.",
        "1,20",
        "1e2",
        "1.0000001",
        " 1",
        "1 ",
        "1_000",
        "NaN",
        "١",
        "79228162514264337593543950336",
        "79228162514264337593543950335.1",
    ] {
        assert!(
            matches!(invalid.parse::<Amount>(), Err(Error::InvalidAmount)),
            "{invalid}"
        );
    }
    assert_eq!(Amount::from_minor_units(0), Err(Error::InvalidAmount));
    Ok(())
}

#[test]
fn fractional_kopecks_are_not_silently_rounded() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Test)?;
    let request = PaymentRequest::new("1.001".parse()?);
    assert_eq!(
        client.build_payment_url(&request),
        Err(Error::InvalidPaymentPrecision)
    );
    let request = PaymentRequest::new("1.010000".parse()?);
    assert_eq!(
        fields(&client.build_payment_url(&request)?)?
            .get("OutSum")
            .map(String::as_str),
        Some("1.01")
    );
    Ok(())
}

#[test]
fn invoice_ids_follow_the_documented_range() -> TestResult {
    assert_eq!(InvoiceId::new(0), Err(Error::InvalidInvoiceId));
    assert_eq!(InvoiceId::new(i64::MAX as u64)?.get(), i64::MAX as u64);
    assert_eq!(
        InvoiceId::new(i64::MAX as u64 + 1),
        Err(Error::InvalidInvoiceId)
    );
    Ok(())
}

#[test]
fn description_limit_counts_unicode_characters() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Test)?;
    let request = PaymentRequest::new("1".parse()?).description("я".repeat(100));
    assert!(client.build_payment_url(&request).is_ok());
    let request = PaymentRequest::new("1".parse()?).description("я".repeat(101));
    assert_eq!(
        client.build_payment_url(&request),
        Err(Error::DescriptionTooLong)
    );
    Ok(())
}

#[test]
fn custom_names_are_validated_and_duplicates_do_not_overwrite_values() -> TestResult {
    let mut custom = CustomParameters::new();
    for invalid in [
        "",
        "Shp_",
        "shp_order",
        "Shp_заказ",
        "Shp_a-b",
        "Shp_a:b",
        "Shp_a=b",
        "OutSum",
    ] {
        assert_eq!(
            custom.insert(invalid, "value"),
            Err(Error::InvalidCustomParameter)
        );
    }
    custom.insert("Shp_order", "first")?;
    assert_eq!(
        custom.insert("Shp_order", "second"),
        Err(Error::DuplicateParameter)
    );
    assert_eq!(custom.get("Shp_order"), Some("first"));
    Ok(())
}

#[test]
fn duplicated_decoded_result_fields_are_rejected() -> TestResult {
    let client = client(HashAlgorithm::Md5, Environment::Test)?;
    let base = "OutSum=100.000000&InvId=450009&SignatureValue=1abad979ee03e586478f578b5e37f180";
    for duplicate in [
        "OutSum=100.000000",
        "%49nvId=450009",
        "SignatureValue=x",
        "Shp_order=a&Shp_order=a",
    ] {
        let body = format!("{base}&{duplicate}");
        assert!(matches!(
            client.verify_result(body.as_bytes()),
            Err(Error::DuplicateParameter)
        ));
    }
    Ok(())
}

#[test]
fn invalid_form_encoding_is_rejected() -> TestResult {
    let client = client(HashAlgorithm::Md5, Environment::Test)?;
    for invalid in [
        b"OutSum=%".as_slice(),
        b"OutSum=%0",
        b"OutSum=%GG",
        b"OutSum=%FF",
        b"OutSum=\xff",
        b"%FF=value",
        b"OutSum=%C0%AF",
    ] {
        assert!(matches!(
            client.verify_result(invalid),
            Err(Error::InvalidFormEncoding)
        ));
    }
    Ok(())
}

#[test]
fn required_result_fields_are_checked() -> TestResult {
    let client = client(HashAlgorithm::Md5, Environment::Test)?;
    for (body, field) in [
        ("", "OutSum"),
        ("OutSum=", "OutSum"),
        ("OutSum=1", "InvId"),
        ("OutSum=1&InvId=1", "SignatureValue"),
    ] {
        assert!(
            matches!(client.verify_result(body.as_bytes()), Err(Error::MissingField(name)) if name == field)
        );
    }
    Ok(())
}

#[test]
fn malformed_signatures_do_not_panic() -> TestResult {
    let client = client(HashAlgorithm::Md5, Environment::Test)?;
    for signature in [
        "abc",
        "g".repeat(32).as_str(),
        "я".repeat(16).as_str(),
        "0".repeat(32).as_str(),
        "0".repeat(34).as_str(),
    ] {
        let body = format!("OutSum=100.000000&InvId=450009&SignatureValue={signature}");
        assert!(matches!(
            client.verify_result(body.as_bytes()),
            Err(Error::InvalidSignature)
        ));
    }
    Ok(())
}

#[test]
fn wrong_password_cannot_verify_a_payment() -> TestResult {
    let client = Client::builder()
        .merchant_login("Test1999")
        .password1("password_1")
        .password2("wrong_password")
        .environment(Environment::Production)
        .hash_algorithm(HashAlgorithm::Md5)
        .build()?;
    let body = b"OutSum=100.000000&InvId=450009&SignatureValue=1abad979ee03e586478f578b5e37f180";
    assert!(matches!(
        client.verify_result(body),
        Err(Error::InvalidSignature)
    ));
    Ok(())
}

#[test]
fn unsigned_metadata_is_not_needed_for_signature_verification() -> TestResult {
    let body = b"OutSum=100.000000&InvId=450009&SignatureValue=1abad979ee03e586478f578b5e37f180&Fee=0.1&EMail=other%40example.com&PaymentMethod=Other&FutureField=value";
    let result = client(HashAlgorithm::Md5, Environment::Test)?.verify_result(body)?;
    assert_eq!(result.amount(), "100".parse()?);
    Ok(())
}

#[test]
fn configuration_requires_an_explicit_environment_and_algorithm() {
    let builder = Client::builder()
        .merchant_login("shop")
        .password1("first")
        .password2("second");
    assert!(matches!(
        builder.build(),
        Err(Error::MissingField("environment"))
    ));
    let builder = Client::builder()
        .merchant_login("shop")
        .password1("first")
        .password2("second")
        .environment(Environment::Test);
    assert!(matches!(
        builder.build(),
        Err(Error::MissingField("hash_algorithm"))
    ));
}

#[test]
fn empty_credentials_are_rejected_without_exposing_values() {
    assert!(matches!(
        Client::builder().build(),
        Err(Error::MissingField("MerchantLogin"))
    ));
    assert!(matches!(
        Client::builder().merchant_login(" ").build(),
        Err(Error::MissingField("MerchantLogin"))
    ));
    assert!(matches!(
        Client::builder()
            .merchant_login("shop")
            .password1("")
            .build(),
        Err(Error::MissingField("Password1"))
    ));
    assert!(matches!(
        Client::builder()
            .merchant_login("shop")
            .password1("first")
            .password2("")
            .build(),
        Err(Error::MissingField("Password2"))
    ));
}

#[test]
fn debug_output_does_not_expose_secrets() -> TestResult {
    let builder = Client::builder()
        .merchant_login("shop")
        .password1("secret-first")
        .password2("secret-second")
        .environment(Environment::Test)
        .hash_algorithm(HashAlgorithm::Sha256);
    let builder_debug = format!("{builder:?}");
    assert!(!builder_debug.contains("secret-first"));
    assert!(!builder_debug.contains("secret-second"));
    let client = builder.build()?;
    let debug = format!("{:?}", client.clone());
    assert!(!debug.contains("secret-first"));
    assert!(!debug.contains("secret-second"));
    Ok(())
}
