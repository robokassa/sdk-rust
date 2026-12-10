//! проверка JWS ResultURL2 по независимым RSA-векторам OpenSSL
#![cfg(feature = "http")]

use std::{collections::BTreeMap, error::Error as StdError};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use robokassa::{
    Client, Environment, Error, HashAlgorithm, InvoiceId,
    result_url2::{ResultUrl2State, ResultUrl2Verifier},
};

type TestResult = Result<(), Box<dyn StdError>>;
const PEM: &[u8] = include_bytes!("fixtures/result_url2/trusted.pem");
const DER: &[u8] = include_bytes!("fixtures/result_url2/trusted.der");

fn vectors() -> Result<BTreeMap<String, String>, serde_json::Error> {
    serde_json::from_str(include_str!("fixtures/result_url2/vectors.json"))
}

fn client(environment: Environment) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("my-shop")
        .password1("not-a-JWS-key")
        .password2("not-a-JWS-key-either")
        .environment(environment)
        .hash_algorithm(HashAlgorithm::Md5)
        .build()
}

fn replace_part(token: &str, part: usize, bytes: &[u8]) -> String {
    let mut parts: Vec<_> = token.split('.').map(str::to_owned).collect();
    parts[part] = URL_SAFE_NO_PAD.encode(bytes);
    parts.join(".")
}

#[test]
fn pem_and_der_verify_independent_openssl_vectors_and_documented_fields() -> TestResult {
    let vectors = vectors()?;
    let client = client(Environment::Production)?;
    for verifier in [
        ResultUrl2Verifier::from_pem(PEM)?,
        ResultUrl2Verifier::from_der(DER)?,
    ] {
        let notification =
            client.verify_result2(&serde_json::to_vec(&vectors["ok"])?, &verifier)?;
        assert_eq!(notification.shop(), "my-shop");
        assert_eq!(notification.invoice_id(), InvoiceId::new(1234829)?);
        assert_eq!(
            notification.op_key(),
            "14D2B521-4EAB-492A-9D91-00D12FF24D57-1NvHQWRwf"
        );
        assert_eq!(notification.payment_method(), "BankCard");
        assert_eq!(notification.inc_sum().to_string(), "10.00");
        assert_eq!(notification.raw_inc_sum(), "10.00");
        assert_eq!(notification.version(), "1.0.0");
        assert_eq!(notification.timestamp().unix_timestamp(), 1691186412);
        assert_eq!(notification.acknowledgement(), "OK1234829");
        assert_eq!(notification.state(), &ResultUrl2State::Succeeded);
    }
    Ok(())
}

#[test]
fn held_successful_and_unknown_states_are_never_conflated() -> TestResult {
    let vectors = vectors()?;
    let client = client(Environment::Production)?;
    let verifier = ResultUrl2Verifier::from_pem(PEM)?;
    for (name, held, succeeded) in [
        ("ok", false, true),
        ("hold", true, false),
        ("unknown_state", false, false),
        ("lowercase_ok", false, false),
    ] {
        let result = client.verify_result2_jws(&vectors[name], &verifier)?;
        assert_eq!(result.state().is_held(), held);
        assert_eq!(result.state().is_succeeded(), succeeded);
    }
    let unknown = client.verify_result2_jws(&vectors["unknown_state"], &verifier)?;
    assert_eq!(
        unknown.state(),
        &ResultUrl2State::Unknown("NEW_PROVIDER_STATE".into())
    );
    Ok(())
}

#[test]
fn original_signed_encoding_is_used_including_whitespace_and_unicode() -> TestResult {
    let vectors = vectors()?;
    let result = client(Environment::Production)?.verify_result2_jws(
        &vectors["extra_whitespace_unicode"],
        &ResultUrl2Verifier::from_pem(PEM)?,
    )?;
    assert!(result.state().is_succeeded());
    assert_eq!(result.shop(), "my-shop");
    Ok(())
}

#[test]
fn invoice_ids_preserve_acknowledgement_format_and_obey_existing_limits() -> TestResult {
    let vectors = vectors()?;
    let client = client(Environment::Production)?;
    let verifier = ResultUrl2Verifier::from_der(DER)?;
    let result = client.verify_result2_jws(&vectors["leading_invoice_id"], &verifier)?;
    assert_eq!(result.invoice_id(), InvoiceId::new(1234829)?);
    assert_eq!(result.acknowledgement(), "OK0001234829");
    assert_eq!(
        client
            .verify_result2_jws(&vectors["max_invoice_id"], &verifier)?
            .invoice_id()
            .get(),
        i64::MAX as u64
    );
    for name in [
        "id_zero",
        "id_negative",
        "id_overflow",
        "id_empty",
        "id_number",
        "id_plus",
    ] {
        assert!(
            client
                .verify_result2_jws(&vectors[name], &verifier)
                .is_err(),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn client_sum_is_exact_without_float_or_amount_precision_restrictions() -> TestResult {
    let vectors = vectors()?;
    let client = client(Environment::Production)?;
    let verifier = ResultUrl2Verifier::from_pem(PEM)?;
    let result = client.verify_result2_jws(&vectors["exact_sum"], &verifier)?;
    assert_eq!(result.inc_sum().to_string(), "123456789012345.1234567");
    assert_eq!(result.raw_inc_sum(), "123456789012345.1234567");
    assert!(
        client
            .verify_result2_jws(&vectors["zero_sum"], &verifier)?
            .inc_sum()
            .is_zero()
    );
    for name in [
        "sum_number",
        "sum_empty",
        "sum_invalid",
        "sum_overflow",
        "sum_precision",
        "sum_null",
    ] {
        assert!(
            client
                .verify_result2_jws(&vectors[name], &verifier)
                .is_err(),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn signature_alone_cannot_authorize_a_different_shop() -> TestResult {
    let vectors = vectors()?;
    let client = client(Environment::Production)?;
    let verifier = ResultUrl2Verifier::from_pem(PEM)?;
    for name in ["wrong_shop", "shop_case"] {
        assert_eq!(
            client.verify_result2_jws(&vectors[name], &verifier).err(),
            Some(Error::ResultUrl2MerchantMismatch)
        );
    }
    Ok(())
}

#[test]
fn unsupported_algorithms_and_critical_extensions_fail_closed() -> TestResult {
    let vectors = vectors()?;
    let client = client(Environment::Production)?;
    let verifier = ResultUrl2Verifier::from_pem(PEM)?;
    for name in [
        "alg_none",
        "alg_HS256",
        "alg_RS384",
        "alg_RS512",
        "alg_PS256",
        "alg_rs256",
        "hmac_with_certificate",
        "bad_typ",
        "null_typ",
        "duplicate_alg",
        "missing_alg",
        "critical",
        "critical_empty",
        "critical_null",
        "b64_false",
        "b64_true",
    ] {
        assert!(
            client
                .verify_result2_jws(&vectors[name], &verifier)
                .is_err(),
            "{name}"
        );
    }
    assert!(
        client
            .verify_result2_jws(&vectors["no_typ"], &verifier)?
            .state()
            .is_succeeded()
    );
    Ok(())
}

#[test]
fn only_the_explicit_certificate_is_trusted_regardless_of_header_keys() -> TestResult {
    let vectors = vectors()?;
    let client = client(Environment::Production)?;
    let verifier = ResultUrl2Verifier::from_pem(PEM)?;
    assert!(
        client
            .verify_result2_jws(&vectors["untrusted_key_headers"], &verifier)?
            .state()
            .is_succeeded()
    );
    let other = ResultUrl2Verifier::from_pem(include_bytes!("fixtures/result_url2/other.pem"))?;
    assert_eq!(
        client.verify_result2_jws(&vectors["ok"], &other).err(),
        Some(Error::InvalidSignature)
    );
    let weak = ResultUrl2Verifier::from_pem(include_bytes!("fixtures/result_url2/weak.pem"))?;
    assert_eq!(
        client.verify_result2_jws(&vectors["weak_key"], &weak).err(),
        Some(Error::InvalidSignature)
    );
    Ok(())
}

#[test]
fn tampering_any_signed_part_is_rejected_before_business_payload_parsing() -> TestResult {
    let vectors = vectors()?;
    let token = &vectors["ok"];
    let client = client(Environment::Production)?;
    let verifier = ResultUrl2Verifier::from_pem(PEM)?;
    for (part, bytes) in [
        (
            0,
            br#"{"alg":"RS256","typ":"JWT","kid":"changed"}"#.as_slice(),
        ),
        (1, br#"{"header":"#.as_slice()),
    ] {
        let modified = replace_part(token, part, bytes);
        assert_eq!(
            client.verify_result2_jws(&modified, &verifier).err(),
            Some(Error::InvalidSignature)
        );
    }
    let signature = token.split('.').nth(2).ok_or("missing signature")?;
    let mut signature = URL_SAFE_NO_PAD.decode(signature)?;
    signature[0] ^= 1;
    assert_eq!(
        client
            .verify_result2_jws(&replace_part(token, 2, &signature), &verifier)
            .err(),
        Some(Error::InvalidSignature)
    );
    Ok(())
}

#[test]
fn missing_fields_duplicate_fields_and_invalid_signed_payloads_are_rejected() -> TestResult {
    let vectors = vectors()?;
    let client = client(Environment::Production)?;
    let verifier = ResultUrl2Verifier::from_der(DER)?;
    for name in [
        "missing_type",
        "missing_version",
        "missing_timestamp",
        "missing_shop",
        "missing_opKey",
        "missing_invId",
        "missing_paymentMethod",
        "missing_incSum",
        "missing_state",
        "duplicate_shop",
        "duplicate_state",
        "duplicate_type",
        "invalid_payload_json",
        "empty_key",
        "empty_version",
        "other_type",
        "no_header",
        "no_data",
        "state_number",
        "state_null",
        "timestamp_text",
        "timestamp_overflow",
        "timestamp_fraction",
        "timestamp_range",
        "timestamp_number",
    ] {
        assert!(
            client
                .verify_result2_jws(&vectors[name], &verifier)
                .is_err(),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn body_and_compact_token_have_explicit_separate_entry_points() -> TestResult {
    let vectors = vectors()?;
    let token = &vectors["ok"];
    let client = client(Environment::Production)?;
    let verifier = ResultUrl2Verifier::from_pem(PEM)?;
    assert!(client.verify_result2(token.as_bytes(), &verifier).is_err());
    let body = serde_json::to_vec(token)?;
    assert!(
        client
            .verify_result2_jws(std::str::from_utf8(&body)?, &verifier)
            .is_err()
    );
    let body = format!(" \n{}\r\n", String::from_utf8(body)?);
    assert!(
        client
            .verify_result2(body.as_bytes(), &verifier)?
            .state()
            .is_succeeded()
    );
    for body in [
        "{}",
        "null",
        "true",
        "[]",
        r#"{"token":"anything"}"#,
        r#""a.b.c" {}"#,
    ] {
        assert!(client.verify_result2(body.as_bytes(), &verifier).is_err());
    }
    Ok(())
}

#[test]
fn malformed_base64url_parts_or_wrong_part_count_never_pass() -> TestResult {
    let vectors = vectors()?;
    let token = &vectors["ok"];
    let parts: Vec<_> = token.split('.').collect();
    let client = client(Environment::Production)?;
    let verifier = ResultUrl2Verifier::from_pem(PEM)?;
    for malformed in [
        "".to_owned(),
        "a.b".into(),
        "a.b.c.d".into(),
        format!(".{}.{}", parts[1], parts[2]),
        format!("{}..{}", parts[0], parts[2]),
        format!("{}.{}.", parts[0], parts[1]),
        format!("{token}="),
        format!(" {token}"),
        format!("{token}\n"),
        format!("{}.é.{}", parts[0], parts[2]),
        format!("{}=.{}.{}", parts[0], parts[1], parts[2]),
    ] {
        assert!(client.verify_result2_jws(&malformed, &verifier).is_err());
    }
    Ok(())
}

#[test]
fn certificate_parsing_rejects_malformed_input_and_ambiguous_chains() -> TestResult {
    for bytes in [b"".as_slice(), b"not a certificate".as_slice(), DER] {
        assert!(matches!(
            ResultUrl2Verifier::from_pem(bytes),
            Err(Error::InvalidResultUrl2Certificate)
        ));
    }
    for bytes in [
        b"".as_slice(),
        b"not DER".as_slice(),
        PEM,
        &DER[..DER.len() - 1],
    ] {
        assert!(matches!(
            ResultUrl2Verifier::from_der(bytes),
            Err(Error::InvalidResultUrl2Certificate)
        ));
    }
    assert!(ResultUrl2Verifier::from_pem(&[PEM, PEM].concat()).is_err());
    assert!(ResultUrl2Verifier::from_der(&[DER, &[0]].concat()).is_err());
    Ok(())
}

#[test]
fn freshness_replay_and_version_policy_are_explicitly_left_to_the_application() -> TestResult {
    let vectors = vectors()?;
    let client = client(Environment::Production)?;
    let verifier = ResultUrl2Verifier::from_pem(PEM)?.clone();
    for _ in 0..2 {
        assert!(
            client
                .verify_result2_jws(&vectors["ok"], &verifier)?
                .state()
                .is_succeeded()
        );
    }
    assert_eq!(
        client
            .verify_result2_jws(&vectors["unknown_version"], &verifier)?
            .version(),
        "1.1.0"
    );
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ResultUrl2Verifier>();
    Ok(())
}

#[test]
fn test_mode_is_rejected_and_payment_hash_settings_do_not_control_rs256() -> TestResult {
    let vectors = vectors()?;
    let verifier = ResultUrl2Verifier::from_pem(PEM)?;
    let test_client = client(Environment::Test)?;
    assert_eq!(
        test_client.verify_result2(b"invalid", &verifier).err(),
        Some(Error::ProductionOnly("ResultURL2"))
    );
    assert_eq!(
        test_client.verify_result2_jws("invalid", &verifier).err(),
        Some(Error::ProductionOnly("ResultURL2"))
    );
    for algorithm in [
        HashAlgorithm::Md5,
        HashAlgorithm::Ripemd160,
        HashAlgorithm::Sha1,
        HashAlgorithm::Sha256,
        HashAlgorithm::Sha384,
        HashAlgorithm::Sha512,
    ] {
        let client = Client::builder()
            .merchant_login("my-shop")
            .password1("first")
            .password2("second")
            .environment(Environment::Production)
            .hash_algorithm(algorithm)
            .build()?;
        assert!(
            client
                .verify_result2_jws(&vectors["ok"], &verifier)?
                .state()
                .is_succeeded()
        );
    }
    Ok(())
}
