//! проверка CoFPayment по независимым эталонным подписям

use std::{collections::BTreeMap, error::Error as StdError};

use robokassa::{
    Amount, Client, Culture, CustomParameters, Environment, Error, HashAlgorithm, InvoiceId,
    PaymentRequest,
    saved_card::{SavedCardPaymentRequest, SavedCardToken},
};

type TestResult = Result<(), Box<dyn StdError>>;
const TOKEN: &str = "E1253728-48A9-488D-A045-9954C442AF5C-qNavrXC6Y4";
const CALLBACK: &str = "https://shop.example/result2?a=1&b=тест+%2F";
const ENDPOINT: &str = "https://auth.robokassa.ru/Merchant/Payment/CoFPayment";
const VECTORS: &[(HashAlgorithm, &str, &str, &str, &str)] = &[
    (
        HashAlgorithm::Md5,
        "f01c24b5c576ff097ed8c3620ed1ca00",
        "30109a3fd8c7fbcb63fc871bcd4e50f1",
        "2a7d879cef830e47ffa6519119fd92f3",
        "8484c1bd9248f6aa32eaf1024ac79c38",
    ),
    (
        HashAlgorithm::Ripemd160,
        "32c3850fe972726687cc9e2f996fd8f4c361ae03",
        "1fe5a8f33c9d435767e9e163c6b64544f67e304a",
        "09e5fa062015a1a46a1f5fb3467447b975eff9cf",
        "81d923448efddcf5756d7ddcbec014b29bc565eb",
    ),
    (
        HashAlgorithm::Sha1,
        "ebb33e05b703f6a2e29d78b7380033146bc52972",
        "7ca782984f02d5c21cbe4ef3ede9b4f02fd247d3",
        "5f2646a5ab4b6f2b784c7e21d0e692d581597b8a",
        "7c928081aba997d8bfbd1b1c0bc7072dfbfd979d",
    ),
    (
        HashAlgorithm::Sha256,
        "4f4db6c0c9d98f2cd21864903dd4a0e82b6ef83ca9911547421e3f2294b14027",
        "b0023fe56b830bdd4764a9f5cc9fe47fffd49b22603a5ea43d4ae7e450826fc3",
        "7af3a5a07ecd6a48723f0485ad1fe28ec24b0c8666c01a9619740dd8f43eefde",
        "0490e31949367440a8d318b0e2b6ca8d31b52a634bb642c7d084fa8186ddc78e",
    ),
    (
        HashAlgorithm::Sha384,
        "aaae61e1358ef4b983d513473f500cb070398ba69e928177d0cc9233bfc1bae8d1572cd57283269bd59bcc47b0d9085c",
        "e95711f78c562c0a72c56ae3739db9a5a6ad8298e6dcb8bce859055cb0dd44f51f64c2dc1126a2aaaab68571868f25e8",
        "8a4ce18751dadfe16bf2e7386f2f33d224383b7f4d1db57eb38d208d5190b4d9c15cadbd266d1462d1c4f875d7279563",
        "dc00462dd81f13231e2f8e81c265719be364f8816ee95b7c8ec9524468c7a7fe276f8d7a32d15393368fe465f30aa461",
    ),
    (
        HashAlgorithm::Sha512,
        "5e775f0bcaf4212813604895ce3c79c72513174c3574e58084b7229d17867705094d4baf80908e8eb6afe2763193612bae0f90259d71c1dac9baac3acb7aa367",
        "77aae77ea0fef1f3b0df1397b8e6e50bb157b89c4b6358a9bf255c18d3fc0f1aa2b69d2076e9b366bcbc29cb6b5a3d4cf1102729b7f98e419d4873cc070e4193",
        "f328d360858a0b10ff27764cbc419eda6d129d7106f27d94f896f1d77cf1427d374eb3e390780e79045a2906b2e6b5475018d596e896b4f11ac327aedf61d955",
        "30db0655777cdc305eb230c58ff9d63bfb5b1e26f832d3eb701dc9203af44cc8997ac5c2645aa399c615d5816825cf433603541a75803360c6f656a789f93366",
    ),
];

fn client(algorithm: HashAlgorithm, environment: Environment) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("Test1999")
        .password1("password_1")
        .password2("not-for-cof")
        .environment(environment)
        .hash_algorithm(algorithm)
        .sdk_marker(false)
        .build()
}

fn custom() -> Result<CustomParameters, Error> {
    let mut custom = CustomParameters::new();
    custom.insert("Shp_z", "42")?;
    custom.insert("Shp_a", "а+&")?;
    Ok(custom)
}

fn request() -> Result<SavedCardPaymentRequest, Error> {
    Ok(
        SavedCardPaymentRequest::new(SavedCardToken::new(TOKEN)?, "100".parse()?)
            .invoice_id(InvoiceId::new(678678)?)
            .custom_parameters(custom()?),
    )
}

fn fields(form: &robokassa::PaymentForm) -> BTreeMap<String, String> {
    form.fields().iter().cloned().collect()
}

#[test]
fn token_and_callback_signatures_match_independent_vectors_for_all_algorithms() -> TestResult {
    for (algorithm, token, callback, _, _) in VECTORS {
        let client = client(*algorithm, Environment::Production)?;
        for (request, expected) in [
            (request()?, token),
            (request()?.result_url2(CALLBACK), callback),
        ] {
            let form = client.build_saved_card_payment_form(&request)?;
            assert_eq!(form.action(), ENDPOINT);
            let form_fields = fields(&form);
            assert_eq!(
                form_fields.get("SignatureValue").map(String::as_str),
                Some(*expected)
            );
            assert_eq!(form_fields.get("Token").map(String::as_str), Some(TOKEN));
        }
    }
    Ok(())
}

#[cfg(feature = "receipt")]
#[test]
fn receipt_precedes_callback_and_token_in_the_signed_payload() -> TestResult {
    use robokassa::receipts::{PaymentReceipt, PaymentReceiptItem, ReceiptTax};

    for (algorithm, _, _, receipt, both) in VECTORS {
        let client = client(*algorithm, Environment::Production)?;
        for (callback, expected) in [(None, receipt), (Some(CALLBACK), both)] {
            let receipt = PaymentReceipt::new(vec![PaymentReceiptItem::new(
                "Товар",
                1.into(),
                100.into(),
                ReceiptTax::None,
            )]);
            let mut request = request()?.receipt(receipt);
            if let Some(callback) = callback {
                request = request.result_url2(callback);
            }
            let form = client.build_saved_card_payment_form(&request)?;
            assert_eq!(
                fields(&form).get("SignatureValue").map(String::as_str),
                Some(*expected)
            );
            assert!(form.encoded_body().contains("Receipt=%257B%2522items%2522"));
        }
    }
    Ok(())
}

#[test]
fn url_and_form_use_the_cof_endpoint_and_encode_callback_once_for_transport() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let request = request()?
        .result_url2(CALLBACK)
        .description("Платёж + &")
        .email("buyer+tag@example.com")
        .culture(Culture::En);
    let form = client.build_saved_card_payment_form(&request)?;
    let url = client.build_saved_card_payment_url(&request)?;
    assert_eq!(url, format!("{}?{}", form.action(), form.encoded_body()));
    assert!(url.starts_with(&format!("{ENDPOINT}?")));
    let parsed: BTreeMap<_, _> = form_urlencoded::parse(form.encoded_body().as_bytes())
        .into_owned()
        .collect();
    assert_eq!(parsed, fields(&form));
    assert_eq!(parsed.len(), 11);
    assert_eq!(parsed.get("ResultUrl2").map(String::as_str), Some(CALLBACK));
    assert_eq!(
        parsed.get("Description").map(String::as_str),
        Some("Платёж + &")
    );
    assert_eq!(
        parsed.get("Email").map(String::as_str),
        Some("buyer+tag@example.com")
    );
    assert_eq!(parsed.get("Culture").map(String::as_str), Some("en"));
    assert_eq!(parsed.get("OutSum").map(String::as_str), Some("100.00"));
    assert_eq!(parsed.get("InvId").map(String::as_str), Some("678678"));
    for forbidden in [
        "IsTest",
        "Recurring",
        "StepByStep",
        "PreviousInvoiceID",
        "IncCurrLabel",
        "PaymentMethods",
        "Encoding",
    ] {
        assert!(!parsed.contains_key(forbidden));
    }
    Ok(())
}

#[test]
fn absent_invoice_id_keeps_an_empty_signature_slot_and_is_not_sent_as_zero() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let request = SavedCardPaymentRequest::new(SavedCardToken::new(TOKEN)?, "100".parse()?);
    let form = fields(&client.build_saved_card_payment_form(&request)?);
    assert!(!form.contains_key("InvId"));
    assert!(!form.contains_key("Receipt"));
    assert!(!form.contains_key("ResultUrl2"));
    assert_eq!(
        form.get("SignatureValue").map(String::as_str),
        Some("29d05f48c4416e2f739621bb712685fa4db607fb299c32a6a41989a939929a8f")
    );
    Ok(())
}

#[test]
fn token_is_opaque_and_transport_encoding_preserves_its_original_bytes() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let token = "not-a-uuid+/%&тест";
    let request = SavedCardPaymentRequest::new(SavedCardToken::new(token)?, "1".parse()?);
    let body = client
        .build_saved_card_payment_form(&request)?
        .encoded_body();
    let parsed: BTreeMap<_, _> = form_urlencoded::parse(body.as_bytes())
        .into_owned()
        .collect();
    assert_eq!(parsed.get("Token").map(String::as_str), Some(token));
    for empty in ["", " ", "\r\n\t"] {
        assert!(matches!(
            SavedCardToken::new(empty),
            Err(Error::MissingField("Token"))
        ));
    }
    Ok(())
}

#[test]
fn token_request_and_form_debug_output_hide_token_including_clones() -> TestResult {
    let token = SavedCardToken::new("sensitive-op-key")?;
    assert_eq!(token.as_str(), "sensitive-op-key");
    assert!(!format!("{:?}", token.clone()).contains("sensitive-op-key"));
    let request = SavedCardPaymentRequest::new(token, "1".parse()?);
    assert!(!format!("{:?}", request.clone()).contains("sensitive-op-key"));
    let form = client(HashAlgorithm::Sha256, Environment::Production)?
        .build_saved_card_payment_form(&request)?;
    assert!(!format!("{:?}", form.clone()).contains("sensitive-op-key"));
    assert_eq!(
        fields(&form).get("Token").map(String::as_str),
        Some("sensitive-op-key")
    );
    Ok(())
}

#[test]
fn sdk_marker_is_signed_for_saved_cards_without_changing_request_custom_parameters() -> TestResult {
    let plain = client(HashAlgorithm::Sha256, Environment::Production)?;
    let marked = Client::builder()
        .merchant_login("Test1999")
        .password1("password_1")
        .password2("not-for-cof")
        .environment(Environment::Production)
        .hash_algorithm(HashAlgorithm::Sha256)
        .build()?;
    let request = request()?.result_url2(CALLBACK);
    let auto_form = marked.build_saved_card_payment_form(&request)?;
    assert_eq!(
        fields(&auto_form).get("Shp_sdk").map(String::as_str),
        Some("sdk_rust")
    );
    let mut manual = custom()?;
    manual.insert("Shp_sdk", "sdk_rust")?;
    let manual = request.clone().custom_parameters(manual);
    assert_eq!(
        plain.build_saved_card_payment_form(&manual)?.encoded_body(),
        auto_form.encoded_body()
    );
    assert_eq!(
        marked
            .build_saved_card_payment_form(&manual)?
            .encoded_body(),
        auto_form.encoded_body()
    );
    assert!(!fields(&plain.build_saved_card_payment_form(&request)?).contains_key("Shp_sdk"));
    let mut conflict = custom()?;
    conflict.insert("Shp_sdk", "another-sdk")?;
    assert!(matches!(
        marked.build_saved_card_payment_form(&request.custom_parameters(conflict)),
        Err(Error::InvalidParameter(_))
    ));
    Ok(())
}

#[test]
fn test_mode_is_rejected_by_both_builders_before_returning_a_payment() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Test)?;
    assert!(matches!(
        client.build_saved_card_payment_url(&request()?),
        Err(Error::ProductionOnly("CoFPayment"))
    ));
    assert!(matches!(
        client.build_saved_card_payment_form(&request()?),
        Err(Error::ProductionOnly("CoFPayment"))
    ));
    Ok(())
}

#[test]
fn exact_amounts_description_limits_and_empty_callback_are_checked() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let request = SavedCardPaymentRequest::new(
        SavedCardToken::new(TOKEN)?,
        "123456789012345.67".parse::<Amount>()?,
    )
    .description("я".repeat(100));
    let form = fields(&client.build_saved_card_payment_form(&request)?);
    assert_eq!(
        form.get("OutSum").map(String::as_str),
        Some("123456789012345.67")
    );
    assert!(matches!(
        client.build_saved_card_payment_url(&request.description("я".repeat(101))),
        Err(Error::DescriptionTooLong)
    ));
    let fractional = SavedCardPaymentRequest::new(SavedCardToken::new(TOKEN)?, "1.001".parse()?);
    assert!(matches!(
        client.build_saved_card_payment_form(&fractional),
        Err(Error::InvalidPaymentPrecision)
    ));
    for empty in ["", "   "] {
        assert!(matches!(
            client.build_saved_card_payment_form(&self::request()?.result_url2(empty)),
            Err(Error::MissingField("ResultUrl2"))
        ));
    }
    Ok(())
}

#[test]
fn unsigned_details_do_not_change_signature_and_a_different_token_does() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let first = fields(&client.build_saved_card_payment_form(&request()?)?);
    let details = request()?
        .description("Новое описание")
        .email("new@example.com")
        .culture(Culture::Ru);
    assert_eq!(
        fields(&client.build_saved_card_payment_form(&details)?).get("SignatureValue"),
        first.get("SignatureValue")
    );
    let other =
        SavedCardPaymentRequest::new(SavedCardToken::new("another-op-key")?, "100".parse()?)
            .invoice_id(InvoiceId::new(678678)?)
            .custom_parameters(custom()?);
    assert_ne!(
        fields(&client.build_saved_card_payment_form(&other)?).get("SignatureValue"),
        first.get("SignatureValue")
    );
    Ok(())
}

#[cfg(feature = "receipt")]
#[test]
fn receipt_validation_is_reused_and_mismatched_totals_are_rejected() -> TestResult {
    use robokassa::receipts::{PaymentReceipt, PaymentReceiptItem, ReceiptTax};

    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for sum in ["99.99", "100.001", "-1"] {
        let receipt = PaymentReceipt::new(vec![PaymentReceiptItem::new(
            "Товар",
            1.into(),
            sum.parse()?,
            ReceiptTax::None,
        )]);
        assert!(
            client
                .build_saved_card_payment_form(&request()?.receipt(receipt))
                .is_err()
        );
    }
    assert!(
        client
            .build_saved_card_payment_form(&request()?.receipt(PaymentReceipt::new(Vec::new())))
            .is_err()
    );
    Ok(())
}

#[test]
fn ordinary_forms_keep_the_original_endpoint_and_never_receive_a_token() -> TestResult {
    let client = client(HashAlgorithm::Md5, Environment::Production)?;
    let request = PaymentRequest::new("100".parse()?).invoice_id(InvoiceId::new(678678)?);
    let form = client.build_payment_form(&request)?;
    assert_eq!(
        form.action(),
        "https://auth.robokassa.ru/Merchant/Index.aspx"
    );
    assert_eq!(
        fields(&form).get("SignatureValue").map(String::as_str),
        Some("c5adfa46ee893917da42e108b26bed8b")
    );
    assert!(!fields(&form).contains_key("Token"));
    assert_eq!(
        client.build_payment_url(&request)?,
        format!("{}?{}", form.action(), form.encoded_body())
    );
    Ok(())
}
