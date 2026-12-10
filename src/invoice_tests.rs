use std::error::Error as StdError;

use super::*;

type TestResult = Result<(), Box<dyn StdError>>;

fn client(environment: Environment) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(environment)
        .hash_algorithm(crate::HashAlgorithm::Sha256)
        .sdk_marker(false)
        .build()
}

#[test]
fn invoice_enums_preserve_known_values_and_unknown_strings_exactly() -> TestResult {
    for (raw, expected) in [
        ("OneTime", InvoiceType::OneTime),
        ("Reusable", InvoiceType::Reusable),
        ("FutureType", InvoiceType::Unknown("FutureType".into())),
        ("onetime", InvoiceType::Unknown("onetime".into())),
        (" Новый +&= ", InvoiceType::Unknown(" Новый +&= ".into())),
        ("", InvoiceType::Unknown(String::new())),
    ] {
        let value: InvoiceType = serde_json::from_value(serde_json::json!(raw))?;
        assert_eq!(value, expected);
        assert_eq!(serde_json::to_value(value.clone())?, raw);
        assert_eq!(InvoiceType::from(raw.to_owned()), value);
    }
    for (raw, expected) in [
        ("Paid", InvoiceStatus::Paid),
        ("Expired", InvoiceStatus::Expired),
        ("NotPaid", InvoiceStatus::NotPaid),
        (
            "FutureStatus",
            InvoiceStatus::Unknown("FutureStatus".into()),
        ),
        ("paid", InvoiceStatus::Unknown("paid".into())),
        (" Новый +&= ", InvoiceStatus::Unknown(" Новый +&= ".into())),
        ("", InvoiceStatus::Unknown(String::new())),
    ] {
        let value: InvoiceStatus = serde_json::from_value(serde_json::json!(raw))?;
        assert_eq!(value, expected);
        assert_eq!(serde_json::to_value(value.clone())?, raw);
        assert_eq!(InvoiceStatus::from(raw.to_owned()), value);
        if matches!(&value, InvoiceStatus::Unknown(_)) {
            assert_ne!(value, InvoiceStatus::Paid);
        }
    }
    assert_eq!(InvoiceType::default(), InvoiceType::OneTime);
    Ok(())
}

#[test]
fn invoice_enums_reject_non_string_json_including_tagged_objects() {
    for value in [
        serde_json::json!(null),
        serde_json::json!(42),
        serde_json::json!(true),
        serde_json::json!([]),
        serde_json::json!({"Paid": null}),
        serde_json::json!({"OneTime": null}),
        serde_json::json!({"Unknown": "future"}),
    ] {
        assert!(serde_json::from_value::<InvoiceStatus>(value.clone()).is_err());
        assert!(serde_json::from_value::<InvoiceType>(value).is_err());
    }
}

#[test]
fn invoice_information_and_pages_accept_future_enum_values() -> TestResult {
    let mut fixture: serde_json::Value =
        serde_json::from_str(include_str!("../tests/fixtures/invoice_information.json"))?;
    fixture["invoiceInformation"]["invoiceType"] = "FutureType".into();
    fixture["invoiceInformation"]["invoiceStatus"] = "FutureStatus".into();
    let response: InformationResponse = serde_json::from_value(fixture.clone())?;
    assert_eq!(
        response.invoice.invoice_type,
        InvoiceType::Unknown("FutureType".into())
    );
    assert_eq!(
        response.invoice.invoice_status,
        InvoiceStatus::Unknown("FutureStatus".into())
    );
    assert_eq!(response.invoice.invoice_id, InvoiceId::new(1001)?);
    assert_eq!(response.invoice.amount, "245.50".parse()?);
    let page: InvoicePage = serde_json::from_value(serde_json::json!({
        "invoiceInformationList": [fixture["invoiceInformation"].clone()],
        "total": 1,
    }))?;
    assert_eq!(page.total, 1);
    assert_eq!(page.invoices[0].invoice_type, response.invoice.invoice_type);
    assert_eq!(
        page.invoices[0].invoice_status,
        response.invoice.invoice_status
    );
    Ok(())
}

#[test]
fn request_and_filters_serialize_future_enum_values_as_plain_strings() -> TestResult {
    let mut request = CreateInvoiceRequest::new("100".parse()?);
    request.invoice_type = InvoiceType::Unknown("FutureType".into());
    assert_eq!(
        request.payload(&client(Environment::Production)?)?["InvoiceType"],
        "FutureType"
    );
    let mut filter = InvoiceFilter::new(OffsetDateTime::UNIX_EPOCH, OffsetDateTime::UNIX_EPOCH);
    let defaults = serde_json::to_value(&filter)?;
    assert_eq!(
        defaults["InvoiceTypes"],
        serde_json::json!(["OneTime", "Reusable"])
    );
    assert_eq!(
        defaults["InvoiceStatuses"],
        serde_json::json!(["Paid", "Expired", "NotPaid"])
    );
    filter
        .invoice_types
        .push(InvoiceType::Unknown("FutureType".into()));
    filter
        .invoice_statuses
        .push(InvoiceStatus::Unknown("FutureStatus".into()));
    let payload = serde_json::to_value(&filter)?;
    assert_eq!(
        payload["InvoiceTypes"],
        serde_json::json!(["OneTime", "Reusable", "FutureType"])
    );
    assert_eq!(
        payload["InvoiceStatuses"],
        serde_json::json!(["Paid", "Expired", "NotPaid", "FutureStatus"])
    );
    Ok(())
}

#[test]
fn test_mode_is_injected_as_a_string_and_production_omits_it() -> TestResult {
    let request = CreateInvoiceRequest::new("100.00".parse()?);
    let test = request.payload(&client(Environment::Test)?)?;
    assert_eq!(test["MerchantLogin"], "demo");
    assert_eq!(test["InvoiceType"], "OneTime");
    assert_eq!(test["AdditionalParameters"]["IsTest"], "1");
    assert!(test.get("IsTest").is_none());
    assert!(test.get("InvId").is_none());
    assert_eq!(test["OutSum"].to_string(), "100.00");
    let production = request.payload(&client(Environment::Production)?)?;
    assert!(production["AdditionalParameters"].get("IsTest").is_none());
    Ok(())
}

#[test]
fn holding_is_an_opt_in_string_parameter_in_the_signed_invoice_payload() -> TestResult {
    for environment in [Environment::Test, Environment::Production] {
        let client = client(environment)?;
        let mut request = CreateInvoiceRequest::new("100".parse()?);
        let original = request.payload(&client)?;
        assert!(original["AdditionalParameters"].get("StepByStep").is_none());
        request.additional_parameters.step_by_step = true;
        let payload = request.payload(&client)?;
        assert_eq!(payload["AdditionalParameters"]["StepByStep"], "true");
        assert!(payload.get("StepByStep").is_none());
        let jwt = client.invoice_jwt(&payload)?;
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        let encoded = jwt.split('.').nth(1).ok_or("missing JWT payload")?;
        let signed_payload: serde_json::Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded)?)?;
        assert_eq!(signed_payload["AdditionalParameters"]["StepByStep"], "true");
        request.additional_parameters.step_by_step = false;
        assert_eq!(request.payload(&client)?, original);
    }
    Ok(())
}

#[test]
fn recurring_mother_invoice_uses_a_signed_string_parameter_and_preserves_other_options()
-> TestResult {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

    for environment in [Environment::Test, Environment::Production] {
        let client = client(environment)?;
        let mut request = CreateInvoiceRequest::new("100".parse()?);
        request.additional_parameters.result_url2 = Some("https://example.com/result2".into());
        let original = request.payload(&client)?;
        assert!(original["AdditionalParameters"].get("Recurring").is_none());
        request.additional_parameters.recurring = true;
        let mut payload = request.payload(&client)?;
        assert!(payload.get("Recurring").is_none());
        let token = client.invoice_jwt(&payload)?;
        let encoded = token.split('.').nth(1).ok_or("missing JWT payload")?;
        let signed: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded)?)?;
        assert_eq!(signed["AdditionalParameters"]["Recurring"], "true");
        assert!(signed["AdditionalParameters"].get("StepByStep").is_none());
        assert_eq!(
            signed["AdditionalParameters"]["ResultURL2"],
            "https://example.com/result2"
        );
        payload["AdditionalParameters"]
            .as_object_mut()
            .ok_or("missing parameters")?
            .remove("Recurring");
        assert_eq!(payload, original);
        request.additional_parameters.recurring = false;
        assert_eq!(request.payload(&client)?, original);
    }
    Ok(())
}

#[test]
fn holding_recurring_and_saved_card_modes_are_mutually_exclusive() -> TestResult {
    for environment in [Environment::Test, Environment::Production] {
        let client = client(environment)?;
        for mask in 0u8..8 {
            let mut request = CreateInvoiceRequest::new("100".parse()?);
            request.additional_parameters.step_by_step = mask & 1 != 0;
            request.additional_parameters.recurring = mask & 2 != 0;
            if mask & 4 != 0 {
                request.additional_parameters.token =
                    Some(crate::saved_card::SavedCardToken::new("op-key")?);
            }
            let result = request.payload(&client);
            if mask.count_ones() > 1 {
                assert!(matches!(
                    result,
                    Err(ApiError::Validation(Error::InvalidParameter(
                        "StepByStep, Recurring and Token are mutually exclusive"
                    )))
                ));
            } else {
                assert!(result.is_ok(), "mode {mask} in {environment:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn saved_card_token_is_an_optional_signed_string_parameter_and_is_redacted_in_debug() -> TestResult
{
    use crate::saved_card::SavedCardToken;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

    for environment in [Environment::Test, Environment::Production] {
        let client = client(environment)?;
        let mut request = CreateInvoiceRequest::new("100".parse()?);
        let original = request.payload(&client)?;
        assert!(original["AdditionalParameters"].get("Token").is_none());
        request.additional_parameters.token = Some(SavedCardToken::new("sensitive-op-key")?);
        assert!(!format!("{request:?}").contains("sensitive-op-key"));
        assert!(
            !format!("{:?}", request.additional_parameters.clone()).contains("sensitive-op-key")
        );
        let payload = request.payload(&client)?;
        assert_eq!(payload["AdditionalParameters"]["Token"], "sensitive-op-key");
        assert!(payload.get("Token").is_none());
        let token = client.invoice_jwt(&payload)?;
        let encoded = token.split('.').nth(1).ok_or("missing JWT payload")?;
        let signed: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded)?)?;
        assert_eq!(signed["AdditionalParameters"]["Token"], "sensitive-op-key");
        request.additional_parameters.token = None;
        assert_eq!(request.payload(&client)?, original);
    }
    Ok(())
}

#[test]
fn sdk_marker_is_signed_in_user_fields_without_mutation_or_undocumented_additional_parameters()
-> TestResult {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let plain = client(Environment::Production)?;
    let marked = Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(Environment::Production)
        .hash_algorithm(crate::HashAlgorithm::Sha256)
        .build()?;
    let mut request = CreateInvoiceRequest::new("100".parse()?);
    request
        .user_fields
        .insert("order_source".into(), "website".into());
    let marked_payload = request.payload(&marked)?;
    assert_eq!(marked_payload["UserFields"]["Shp_sdk"], "sdk_rust");
    assert_eq!(marked_payload["UserFields"]["order_source"], "website");
    assert!(
        marked_payload["AdditionalParameters"]
            .get("Shp_sdk")
            .is_none()
    );
    assert!(!request.user_fields.contains_key("Shp_sdk"));
    request
        .user_fields
        .insert("Shp_sdk".into(), "sdk_rust".into());
    assert_eq!(request.payload(&plain)?, marked_payload);
    assert_eq!(request.payload(&marked)?, marked_payload);
    let token = marked.invoice_jwt(&marked_payload)?;
    let encoded = token.split('.').nth(1).ok_or("missing JWT payload")?;
    let signed: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded)?)?;
    assert_eq!(signed["UserFields"]["Shp_sdk"], "sdk_rust");
    request
        .user_fields
        .insert("Shp_sdk".into(), "other-sdk".into());
    assert!(matches!(
        request.payload(&marked),
        Err(ApiError::Validation(Error::InvalidParameter(_)))
    ));
    assert_eq!(
        request.payload(&plain)?["UserFields"]["Shp_sdk"],
        "other-sdk"
    );
    let empty = CreateInvoiceRequest::new("100".parse()?);
    assert_eq!(empty.payload(&marked)?["UserFields"]["Shp_sdk"], "sdk_rust");
    assert!(empty.payload(&plain)?.get("UserFields").is_none());
    Ok(())
}

#[test]
fn invoice_parameters_use_exact_documented_keys_and_string_values() -> TestResult {
    let mut request = CreateInvoiceRequest::new("100.00".parse()?);
    request.invoice_id = Some(InvoiceId::new(42)?);
    request.invoice_type = InvoiceType::Reusable;
    request.culture = Some(Culture::Ru);
    request
        .user_fields
        .insert("order_source".into(), "website".into());
    request.additional_parameters.email = Some("buyer+tag@example.com".into());
    request.additional_parameters.payment_methods = vec!["BankCard".into(), "SBP".into()];
    request.additional_parameters.result_url2 = Some("https://example.com/result?a=1&b=2".into());
    request.additional_parameters.success_url2 = Some("https://example.com/success".into());
    request.additional_parameters.success_url2_method = Some(RedirectMethod::Post);
    request.additional_parameters.fail_url2_method = Some(RedirectMethod::Get);
    let payload = request.payload(&client(Environment::Test)?)?;
    assert_eq!(payload["InvId"], 42);
    assert!(payload.get("InvoiceId").is_none());
    assert_eq!(payload["InvoiceType"], "Reusable");
    assert_eq!(payload["Culture"], "ru");
    assert_eq!(payload["UserFields"]["order_source"], "website");
    let params = &payload["AdditionalParameters"];
    assert_eq!(params["Email"], "buyer+tag@example.com");
    assert_eq!(params["ResultURL2"], "https://example.com/result?a=1&b=2");
    assert_eq!(params["SuccessUrl2Method"], "POST");
    assert_eq!(params["FailUrl2Method"], "GET");
    assert_eq!(params["PaymentMethods"], r#"["BankCard","SBP"]"#);
    assert!(
        params
            .as_object()
            .is_some_and(|object| object.values().all(serde_json::Value::is_string))
    );
    Ok(())
}

#[test]
fn decimal_quantities_and_zero_cost_are_preserved_without_float() -> TestResult {
    let mut item = InvoiceItem::new("Услуга", "1.25".parse()?, "0".parse()?, "none");
    item.payment_method = Some("full_payment".into());
    item.payment_object = Some("service".into());
    let request = CreateInvoiceRequest::from_items(vec![item]);
    let payload = request.payload(&client(Environment::Test)?)?;
    assert!(payload.get("OutSum").is_none());
    assert_eq!(payload["InvoiceItems"][0]["Quantity"].to_string(), "1.25");
    assert_eq!(payload["InvoiceItems"][0]["Cost"].to_string(), "0");
    assert_eq!(payload["InvoiceItems"][0]["PaymentMethod"], "full_payment");
    assert_eq!(payload["InvoiceItems"][0]["PaymentObject"], "service");
    Ok(())
}

#[tokio::test]
async fn invalid_invoice_requests_fail_before_network() -> TestResult {
    let client = client(Environment::Test)?;
    let empty = CreateInvoiceRequest::from_items(Vec::new());
    assert!(matches!(
        client.create_invoice(&empty).await,
        Err(ApiError::Validation(Error::MissingField(_)))
    ));
    for (quantity, cost, field) in [
        ("0", "1", "InvoiceItems.Quantity"),
        ("-1", "1", "InvoiceItems.Quantity"),
        ("1", "-0.01", "InvoiceItems.Cost"),
    ] {
        let item = InvoiceItem::new("Услуга", quantity.parse()?, cost.parse()?, "none");
        assert!(
            matches!(client.create_invoice(&CreateInvoiceRequest::from_items(vec![item])).await, Err(ApiError::Validation(Error::InvalidParameter(name))) if name == field)
        );
    }
    assert!(matches!(
        client
            .deactivate_invoice(DeactivationTarget::EncodedId(String::new()))
            .await,
        Err(ApiError::Validation(Error::InvalidParameter("EncodedId")))
    ));
    Ok(())
}

#[test]
fn identifiers_serialize_as_exactly_one_field() -> TestResult {
    let id: InvoiceUuid = "01234567-89ab-4cde-8f01-23456789abcd".parse()?;
    for (selector, expected) in [
        (InvoiceIdentifier::Id(id), serde_json::json!({"Id":id})),
        (
            InvoiceIdentifier::InvId(InvoiceId::new(123)?),
            serde_json::json!({"InvId":123}),
        ),
    ] {
        let payload = MerchantPayload {
            merchant_login: "demo",
            request: &selector,
        };
        let value = serde_json::to_value(payload)?;
        assert_eq!(value.as_object().map(|value| value.len()), Some(2));
        for (key, val) in expected.as_object().ok_or("expected object")? {
            assert_eq!(value[key], *val);
        }
        assert_eq!(value["MerchantLogin"], "demo");
        let target = DeactivationTarget::from(selector);
        assert_eq!(serde_json::to_value(target)?, expected);
    }
    assert_eq!(
        serde_json::to_value(DeactivationTarget::EncodedId("AbCdEf".into()))?,
        serde_json::json!({"EncodedId":"AbCdEf"})
    );
    assert!("not-a-uuid".parse::<InvoiceUuid>().is_err());
    Ok(())
}

#[test]
fn invoice_dates_use_rfc3339_strings_with_exact_offsets_and_nanoseconds() -> TestResult {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};

    let client = client(Environment::Production)?;
    let mut request = CreateInvoiceRequest::new("1.00".parse()?);
    assert!(request.payload(&client)?.get("ExpirationDate").is_none());
    for raw in [
        "2027-01-02T03:04:05.123456789+03:00",
        "2027-01-02T03:04:05.000000001-04:30",
        "2027-01-02T03:04:05Z",
    ] {
        request.expiration_date = Some(OffsetDateTime::parse(raw, &Rfc3339)?);
        assert_eq!(request.payload(&client)?["ExpirationDate"], raw);
        let mut fixture: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/invoice_information.json"))?;
        for field in ["created", "modified", "expirationDate"] {
            fixture["invoiceInformation"][field] = raw.into();
        }
        let response: InformationResponse = serde_json::from_value(fixture)?;
        assert_eq!(response.invoice.created.format(&Rfc3339)?, raw);
        assert_eq!(response.invoice.modified.format(&Rfc3339)?, raw);
        assert_eq!(
            response
                .invoice
                .expiration_date
                .ok_or("missing expiration")?
                .format(&Rfc3339)?,
            raw
        );
    }
    for invalid in ["2027-01-02T03:04:05", "2027-01-02", "2027-02-30T00:00:00Z"] {
        let mut fixture: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/invoice_information.json"))?;
        fixture["invoiceInformation"]["created"] = invalid.into();
        assert!(serde_json::from_value::<InformationResponse>(fixture).is_err());
    }
    Ok(())
}

#[test]
fn filter_contains_required_fields_and_preserves_decimal_bounds() -> TestResult {
    let mut filter = InvoiceFilter::new(
        time::OffsetDateTime::parse(
            "2026-08-01T00:00:00+03:00",
            &time::format_description::well_known::Rfc3339,
        )?,
        time::OffsetDateTime::parse(
            "2026-08-31T23:59:59+03:00",
            &time::format_description::well_known::Rfc3339,
        )?,
    );
    filter.sum_from = Some(Decimal::ZERO);
    filter.sum_to = Some("123456789012345.123456".parse()?);
    filter.validate()?;
    let payload = serde_json::to_value(MerchantPayload {
        merchant_login: "demo",
        request: &filter,
    })?;
    for key in [
        "MerchantLogin",
        "CurrentPage",
        "PageSize",
        "InvoiceStatuses",
        "DateFrom",
        "DateTo",
        "InvoiceTypes",
    ] {
        assert!(payload.get(key).is_some(), "{key}");
    }
    assert_eq!(payload["CurrentPage"], 1);
    assert_eq!(payload["PageSize"], 20);
    assert_eq!(payload["SumFrom"].to_string(), "0");
    assert_eq!(payload["SumTo"].to_string(), "123456789012345.123456");
    assert_eq!(payload["DateFrom"], "2026-08-01T00:00:00+03:00");
    Ok(())
}

#[tokio::test]
async fn invalid_filter_ranges_fail_before_network() -> TestResult {
    let client = client(Environment::Test)?;
    let mut filter = InvoiceFilter::new(
        time::OffsetDateTime::parse(
            "2026-08-31T00:00:00Z",
            &time::format_description::well_known::Rfc3339,
        )?,
        time::OffsetDateTime::parse(
            "2026-08-01T00:00:00Z",
            &time::format_description::well_known::Rfc3339,
        )?,
    );
    assert!(matches!(
        client.list_invoices(&filter).await,
        Err(ApiError::Validation(Error::InvalidParameter(_)))
    ));
    std::mem::swap(&mut filter.date_from, &mut filter.date_to);
    filter.sum_from = Some(Decimal::TEN);
    filter.sum_to = Some(Decimal::ONE);
    assert!(matches!(
        client.list_invoices(&filter).await,
        Err(ApiError::Validation(Error::InvalidParameter(_)))
    ));
    Ok(())
}

#[test]
fn notification_uses_documented_customer_fields() -> TestResult {
    let mut request = NotifyCustomerRequest::new(InvoiceId::new(1001)?);
    request.email = Some("buyer@example.com".into());
    request.name = Some("Иван".into());
    request.phone = Some("+79990000000".into());
    let payload = serde_json::to_value(MerchantPayload {
        merchant_login: "demo",
        request: &request,
    })?;
    assert_eq!(
        payload,
        serde_json::json!({"MerchantLogin":"demo","InvId":1001,"CustomerNotificationEmail":"buyer@example.com","CustomerNotificationName":"Иван","CustomerNotificationPhone":"+79990000000"})
    );
    Ok(())
}

#[test]
fn reads_documented_invoice_shape_including_nulls_and_extra_fields() -> TestResult {
    let response: InformationResponse =
        serde_json::from_str(include_str!("../tests/fixtures/invoice_information.json"))?;
    assert_eq!(response.invoice.amount, "245.50".parse()?);
    assert_eq!(response.invoice.invoice_id.get(), 1001);
    assert_eq!(response.invoice.invoice_status, InvoiceStatus::NotPaid);
    assert_eq!(
        response
            .invoice
            .user_fields
            .get("order_source")
            .map(String::as_str),
        Some("website")
    );
    assert_eq!(response.invoice.payments[0].sum.to_string(), "245.5");
    assert!(response.invoice.short_invoice_payment_url.is_none());
    let page = serde_json::json!({"invoiceInformationList":[],"total":0,"isSuccess":true});
    assert_eq!(serde_json::from_value::<InvoicePage>(page)?.total, 0);
    Ok(())
}

#[test]
fn rejects_incomplete_invoice_information_and_invalid_ids() -> TestResult {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../tests/fixtures/invoice_information.json"))?;
    for key in [
        "id",
        "invId",
        "invoiceType",
        "created",
        "modified",
        "outSum",
        "invoiceItems",
        "isCustomerNotificationEmailSent",
        "invoiceStatus",
        "aliases",
        "userFields",
        "payments",
        "isWithoutFreeSale",
    ] {
        let mut value = fixture.clone();
        value["invoiceInformation"]
            .as_object_mut()
            .ok_or("expected object")?
            .remove(key);
        assert!(
            serde_json::from_value::<InformationResponse>(value).is_err(),
            "{key}"
        );
    }
    for value in [
        serde_json::json!(0),
        serde_json::json!(-1),
        serde_json::json!(9223372036854775808_u64),
        serde_json::json!("1001"),
    ] {
        assert!(serde_json::from_value::<InvoiceId>(value).is_err());
    }
    Ok(())
}

#[test]
fn json_amounts_never_round_or_use_float() -> TestResult {
    let amount: Amount = serde_json::from_str("123456789012345.123456")?;
    assert_eq!(amount.to_string(), "123456789012345.123456");
    assert_eq!(serde_json::to_string(&amount)?, "123456789012345.123456");
    assert_eq!(serde_json::from_str::<Amount>("1.25e2")?, "125".parse()?);
    assert_eq!(
        serde_json::from_str::<Amount>("1.25e-2")?,
        "0.0125".parse()?
    );
    for invalid in [
        "0",
        "-1",
        "0.0000001",
        "1.1234567",
        "79228162514264337593543950335.1",
        "79228162514264337593543950335.1e-1",
        "1e1000",
        "1e-1000",
        "\"100.00\"",
    ] {
        assert!(
            serde_json::from_str::<Amount>(invalid).is_err(),
            "{invalid}"
        );
    }
    assert!(
        serde_json::from_str::<InvoicePayment>(r#"{"Sum":79228162514264337593543950335.1}"#)
            .is_err()
    );
    Ok(())
}

#[test]
fn http_timeout_must_be_nonzero() {
    let result = Client::builder()
        .merchant_login("demo")
        .password1("p1")
        .password2("p2")
        .environment(Environment::Test)
        .hash_algorithm(crate::HashAlgorithm::Sha256)
        .request_timeout(std::time::Duration::ZERO)
        .build();
    assert!(matches!(
        result,
        Err(Error::InvalidParameter("request_timeout"))
    ));
}
