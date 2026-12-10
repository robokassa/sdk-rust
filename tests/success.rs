//! проверки подписи и строгого разбора возврата покупателя на SuccessURL

use robokassa::{Client, Environment, Error, HashAlgorithm, InvoiceId};

type TestResult = Result<(), Box<dyn std::error::Error>>;
const SHA256: &str = "e68f37a7366860678d4f2aef0c49116f3419912bf33a40ad5288cd39d8a69691";

fn client(algorithm: HashAlgorithm, environment: Environment) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(environment)
        .hash_algorithm(algorithm)
        .sdk_marker(true)
        .build()
}

fn form(signature: &str) -> String {
    form_urlencoded::Serializer::new(String::new())
        .append_pair("Shp_z", "last")
        .append_pair("InvId", "000678678")
        .append_pair("Culture", "ru")
        .append_pair("OutSum", "100.000000")
        .append_pair("Shp_a", "заказ +&=")
        .append_pair("SignatureValue", signature)
        .finish()
}

#[test]
fn signatures_use_password1_raw_values_and_sorted_custom_fields_for_every_algorithm() -> TestResult
{
    for (algorithm, signature) in [
        (HashAlgorithm::Md5, "a20f62a8015f1ee62bd9f122361b3723"),
        (
            HashAlgorithm::Ripemd160,
            "1baa3301bd1d2c589b962e376bb1123b17139d08",
        ),
        (
            HashAlgorithm::Sha1,
            "c8cd6d41f4ed0188068aebf4ccc1edab9f054e29",
        ),
        (HashAlgorithm::Sha256, SHA256),
        (
            HashAlgorithm::Sha384,
            "13231e4c45d08e15753114eb014aa8ea52081cf9b28067205fcdde1bf65785715275695d8eca6e7ce72dc3462042857c",
        ),
        (
            HashAlgorithm::Sha512,
            "bf6605cd13f8a69a18c5635f02d6fd7552331d9a069cd09871ae0d99ef72a3826ef1b238782286af6027e9971e1b2b01437c629b24606ac965fd7d26c26805dd",
        ),
    ] {
        for environment in [Environment::Test, Environment::Production] {
            let client = client(algorithm, environment)?;
            for signature in [signature.to_owned(), signature.to_uppercase()] {
                let form = form(&signature);
                let success = client.verify_success(form.as_bytes())?;
                assert_eq!(success.amount(), "100".parse()?);
                assert_eq!(success.raw_amount(), "100.000000");
                assert_eq!(success.invoice_id(), InvoiceId::new(678678)?);
                assert_eq!(success.custom_parameters().get("Shp_a"), Some("заказ +&="));
                assert_eq!(success.custom_parameters().get("Shp_z"), Some("last"));
                assert_eq!(success.custom_parameters().get("Shp_sdk"), None);
                assert_eq!(success.environment(), environment);
                assert_eq!(
                    client
                        .verify_result(form.as_bytes())
                        .err()
                        .ok_or("expected failure")?,
                    Error::InvalidSignature
                );
            }
        }
    }
    Ok(())
}

#[test]
fn resulturl_signature_is_rejected_by_successurl_and_acknowledgement_is_unchanged() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let body = form("890e80c6f936a476a72c27ec8ba010669dfa6ce8a6e38a9d5a29eaa9dc266090");
    assert_eq!(
        client
            .verify_success(body.as_bytes())
            .err()
            .ok_or("expected failure")?,
        Error::InvalidSignature
    );
    assert_eq!(
        client.verify_result(body.as_bytes())?.acknowledgement(),
        "OK000678678"
    );
    Ok(())
}

#[test]
fn signed_values_cannot_be_changed_or_normalized_and_unsigned_culture_is_ignored() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let body = form(SHA256);
    assert!(
        client
            .verify_success(body.replace("Culture=ru", "Culture=anything").as_bytes())
            .is_ok()
    );
    for altered in [
        body.replace("100.000000", "100.00"),
        body.replace("000678678", "678678"),
        body.replace("Shp_z=last", "Shp_z=other"),
        format!("{body}&Shp_new=value"),
    ] {
        assert_eq!(
            client
                .verify_success(altered.as_bytes())
                .err()
                .ok_or("expected failure")?,
            Error::InvalidSignature
        );
    }
    Ok(())
}

#[test]
fn ambiguous_forms_missing_fields_and_bad_encoding_are_rejected() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let body = form(SHA256);
    for suffix in [
        "&OutSum=1",
        "&%49nvId=2",
        "&SignatureValue=x",
        "&Shp_z=last",
        "&Culture=en",
    ] {
        assert_eq!(
            client
                .verify_success(format!("{body}{suffix}").as_bytes())
                .err()
                .ok_or("expected failure")?,
            Error::DuplicateParameter
        );
    }
    for suffix in ["&extra=%", "&extra=%GG", "&extra=%FF"] {
        assert_eq!(
            client
                .verify_success(format!("{body}{suffix}").as_bytes())
                .err()
                .ok_or("expected failure")?,
            Error::InvalidFormEncoding
        );
    }
    for (key, value) in [
        ("OutSum", "100.000000"),
        ("InvId", "000678678"),
        ("SignatureValue", SHA256),
    ] {
        assert_eq!(
            client
                .verify_success(
                    body.replace(&format!("{key}={value}"), &format!("{key}="))
                        .as_bytes()
                )
                .err()
                .ok_or("expected failure")?,
            Error::MissingField(key)
        );
    }
    Ok(())
}
