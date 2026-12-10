# Robokassa SDK для Rust

SDK для приёма платежей через Robokassa в приложениях на Rust 1.88 и новее.
Поддерживает платёжные ссылки, Invoice API, уведомления об оплате, возвраты,
холдирование, рекуррентные списания, сохранённые карты, фискализацию и SMS.

## Установка

```sh
cargo add robokassa
cargo add tokio --features macros,rt-multi-thread
```

Сетевые методы асинхронные и используют Tokio runtime приложения.

## Создание платежа

```rust,no_run
use std::env;
use robokassa::{
    Client, Culture, Environment, HashAlgorithm, InvoiceId,
    invoices::{CreateInvoiceRequest, InvoiceItem},
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::builder()
        .merchant_login(env::var("ROBOKASSA_LOGIN")?)
        .password1(env::var("ROBOKASSA_TEST_PASSWORD1")?)
        .password2(env::var("ROBOKASSA_TEST_PASSWORD2")?)
        .environment(Environment::Test)
        .hash_algorithm(HashAlgorithm::Md5)
        .build()?;

    let mut request = CreateInvoiceRequest::new("100.00".parse()?);
    request.invoice_id = Some(InvoiceId::new(1001)?);
    request.description = Some("Заказ №1001".into());
    request.culture = Some(Culture::Ru);
    request.invoice_items.push(InvoiceItem::new(
        "Услуга", 1.into(), "100.00".parse()?, "none",
    ));
    request.additional_parameters.email = Some("buyer@example.com".into());
    request.additional_parameters.payment_methods = vec!["BankCard".into(), "SBP".into()];

    let invoice = client.create_invoice(&request).await?;
    println!("{}", invoice.url);
    Ok(())
}
```

Сохраните `id`, `invoice_id` и `url` вместе с заказом. Покупателя направьте на `url`.
Для каждого нового заказа используйте уникальный `InvoiceId`. Без номера счёта
Robokassa назначит его автоматически.

`InvoiceItem.cost` - цена единицы товара, `quantity` - количество. Если сумма
определяется по позициям, создайте запрос через `CreateInvoiceRequest::from_items`.

## Настройка клиента

`Environment::Test` использует тестовую пару паролей. Для рабочего режима передайте
основную пару и выберите `Environment::Production`. Алгоритм должен совпадать
с техническими настройками магазина: `Md5`, `Ripemd160`, `Sha1`, `Sha256`, `Sha384`
или `Sha512`.

```rust,no_run
fn example() -> Result<(), Box<dyn std::error::Error>> {
use std::{env, time::Duration};
use robokassa::{Client, Environment, HashAlgorithm};

let client = Client::builder()
    .merchant_login(env::var("ROBOKASSA_LOGIN")?)
    .password1(env::var("ROBOKASSA_PASSWORD1")?)
    .password2(env::var("ROBOKASSA_PASSWORD2")?)
    .password3(env::var("ROBOKASSA_PASSWORD3")?)
    .environment(Environment::Production)
    .hash_algorithm(HashAlgorithm::Md5)
    .request_timeout(Duration::from_secs(30))
    .build()?;
Ok(())
}
```

Пароль №3 нужен только для создания денежных возвратов. Для остальных операций
его можно не задавать. Refund API использует HMAC-SHA256 по умолчанию; другой
алгоритм задаётся через `ClientBuilder::refund_algorithm` независимо от платёжной подписи.

Переиспользуйте клиент между запросами. Его клоны используют общий пул соединений.
По умолчанию таймаут подключения - 10 секунд, общий таймаут - 30 секунд.
Свой `reqwest::Client` можно передать через `ClientBuilder::http_client`.
При его настройке отключите автоматические повторы и редиректы.

## Доступные методы

| Сценарий | Метод клиента | Документация |
| --- | --- | --- |
| Создать счёт | `create_invoice` | [Invoice API](https://docs.robokassa.ru/ru/invoice-api) |
| Получить счёт или список | `get_invoice`, `list_invoices` | [Invoice API](https://docs.robokassa.ru/ru/invoice-api) |
| Отправить счёт покупателю | `notify_invoice_customer` | [Invoice API](https://docs.robokassa.ru/ru/invoice-api) |
| Деактивировать ссылку | `deactivate_invoice` | [Invoice API](https://docs.robokassa.ru/ru/invoice-api) |
| Собрать ссылку или форму | `build_payment_url`, `build_payment_form` | [Платёжный интерфейс](https://docs.robokassa.ru/ru/pay-interface) |
| Проверить уведомление | `verify_result`, `verify_success`, `verify_result2` | [Уведомления](https://docs.robokassa.ru/ru/notifications-and-redirects) |
| Получить способы оплаты | `get_currencies` | [XML API](https://docs.robokassa.ru/ru/xml-interfaces) |
| Узнать состояние операции | `get_operation_state` | [OpStateExt](https://docs.robokassa.ru/ru/xml-interfaces) |
| Перейти к выбранному способу оплаты | `build_direct_payment_url`, `build_direct_payment_form` | [DirectPayment](https://docs.robokassa.ru/ru/direct-payment) |
| Подтвердить или отменить холд | `confirm_hold`, `cancel_hold` | [Холдирование](https://docs.robokassa.ru/ru/holding.html) |
| Выполнить дочернее списание | `create_recurring_payment` | [Рекуррентные платежи](https://docs.robokassa.ru/ru/recurring-payments) |
| Оплатить сохранённой картой | `build_saved_card_payment_url`, `build_saved_card_payment_form` | [Сохранённые карты](https://docs.robokassa.ru/ru/saving) |
| Создать возврат и проверить статус | `create_refund`, `get_refund_state` | [Возвраты](https://docs.robokassa.ru/ru/refund-api) |
| Зарегистрировать и получить чеки | `register_receipts`, `list_receipts` | [Robokassa Online](https://docs.robokassa.ru/ru/robokassa-online) |
| Отправить второй чек и узнать статус | `attach_second_receipt`, `get_second_receipt_status` | [Второй чек](https://docs.robokassa.ru/ru/second-receipt) |
| Отправить SMS | `send_sms` | [SMS](https://docs.robokassa.ru/ru/sms-notifications) |

## Работа со счетами

```rust,no_run
async fn example(client: &robokassa::Client) -> Result<(), Box<dyn std::error::Error>> {
use robokassa::{InvoiceId, invoices::InvoiceIdentifier};

let invoice_id = InvoiceId::new(1001)?;
let invoice = client.get_invoice(InvoiceIdentifier::InvId(invoice_id)).await?;
println!("{:?}", invoice.invoice_status);

Ok(())
}
```

Отправить счёт покупателю:

```rust,no_run
async fn example(client: &robokassa::Client) -> Result<(), Box<dyn std::error::Error>> {
use robokassa::{InvoiceId, invoices::NotifyCustomerRequest};

let mut notification = NotifyCustomerRequest::new(InvoiceId::new(1001)?);
notification.email = Some("buyer@example.com".into());
client.notify_invoice_customer(&notification).await?;
Ok(())
}
```

Деактивировать ссылку:

```rust,no_run
async fn example(client: &robokassa::Client) -> Result<(), Box<dyn std::error::Error>> {
use robokassa::{InvoiceId, invoices::DeactivationTarget};

client.deactivate_invoice(DeactivationTarget::InvId(InvoiceId::new(1001)?)).await?;
Ok(())
}
```

`InvoiceIdentifier` принимает UUID Robokassa (`Id`) или номер магазина (`InvId`).
Для деактивации также доступен `DeactivationTarget::EncodedId`, последний сегмент
ссылки на оплату. В одном запросе передаётся один идентификатор.

Поиск счетов по периоду:

```rust,no_run
async fn example(client: &robokassa::Client) -> Result<(), Box<dyn std::error::Error>> {
use robokassa::invoices::InvoiceFilter;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

let filter = InvoiceFilter::new(
    OffsetDateTime::parse("2026-12-01T00:00:00+03:00", &Rfc3339)?,
    OffsetDateTime::parse("2026-12-31T23:59:59+03:00", &Rfc3339)?,
);
let page = client.list_invoices(&filter).await?;
for invoice in page.invoices {
    println!("{}: {:?}", invoice.invoice_id, invoice.invoice_status);
}
Ok(())
}
```

Основные статусы счёта: `NotPaid`, `Paid`, `Expired`. По умолчанию создаётся
одноразовая ссылка `InvoiceType::OneTime`; для многоразовой выберите `Reusable`.
Новые строковые значения API сохраняются в `InvoiceStatus::Unknown(String)` и
`InvoiceType::Unknown(String)`. При обратной сериализации передаётся исходная строка.
Подтверждению оплаты соответствует только известный статус `InvoiceStatus::Paid`.
Состояние счёта и состояние платёжной операции через OpStateExt проверяются отдельно.

## Параметры платежа

Настройки Invoice API задаются в `CreateInvoiceRequest.additional_parameters`:

| Сценарий | Поле |
| --- | --- |
| Холдирование | `step_by_step = true` |
| Первый рекуррентный платёж | `recurring = true` |
| Сохранённая карта | `token = Some(SavedCardToken::new(op_key)?)` |
| Предпочтительный способ оплаты | `inc_curr_label` |
| Разрешённые способы оплаты | `payment_methods` |
| Email покупателя | `email` |
| Дополнительное уведомление | `result_url2` |
| Возврат покупателя | `success_url2`, `fail_url2` и методы GET/POST |

`step_by_step`, `recurring` и `token` взаимно исключаются. URL, токены и позиции
передавайте без предварительного JSON- или URL-кодирования.

Суммы используют `Amount`, цены и количества - `rust_decimal::Decimal`.
Плавающая точка не используется. При отправке платежа сумма должна быть точной до
копеек. `InvoiceId` принимает значения от 1 до 9223372036854775807.

Даты с поясом используют `time::OffsetDateTime` и строки RFC 3339.
`CorrectionInfo::base_date` имеет тип `time::Date` и формат `YYYY-MM-DD`.

## Платёжная ссылка без API-запроса

```rust
use robokassa::{Client, CustomParameters, InvoiceId, PaymentRequest};

fn payment_url(client: &Client) -> Result<String, robokassa::Error> {
    let mut custom = CustomParameters::new();
    custom.insert("Shp_order", "order-1001")?;

    let request = PaymentRequest::new("100.00".parse()?)
        .invoice_id(InvoiceId::new(1001)?)
        .description("Заказ №1001")
        .custom_parameters(custom);

    client.build_payment_url(&request)
}
```

`build_payment_url` собирает URL, `build_payment_form` возвращает адрес и поля
POST-формы. Форму отправляет браузер покупателя; экранирование HTML выполняет
шаблонизатор приложения. Для объёмного чека используйте POST.

Пользовательские параметры должны иметь имена вида `Shp_order` и возвращаются
в уведомлениях. Их не нужно сортировать или кодировать вручную.

## Уведомления

### ResultURL

Передавайте исходное тело `application/x-www-form-urlencoded` или query string
GET-запроса без ведущего `?`, без предварительного декодирования.

```rust
use robokassa::{Amount, Client, Error, InvoiceId};

fn process_result(
    client: &Client,
    body: &[u8],
    expected_id: InvoiceId,
    expected_amount: Amount,
    save_payment: impl FnOnce() -> Result<(), Error>,
) -> Result<String, Error> {
    let payment = client.verify_result(body)?;
    if payment.invoice_id() != expected_id || payment.amount() != expected_amount {
        return Err(Error::InvalidParameter("payment does not match order"));
    }
    save_payment()?;
    Ok(payment.acknowledgement())
}
```

SDK проверяет подпись паролем №2 с исходными `OutSum`, `InvId` и всеми `Shp_*`.
До ответа `OK{InvId}` найдите заказ, сверьте сумму и идемпотентно сохраните оплату.
Повторное уведомление должно возвращать тот же ответ без повторной выдачи заказа.

### SuccessURL

`client.verify_success(body)` проверяет подпись возврата покупателя паролем №1.
Используйте результат для страницы оплаты. Статус заказа подтверждайте серверным
уведомлением или запросом состояния операции.

### ResultURL2

```rust,no_run
fn example(client: &robokassa::Client, body: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
use robokassa::result_url2::ResultUrl2Verifier;

let certificate = std::fs::read("/path/to/trusted-jwtsign.cer")?;
let verifier = ResultUrl2Verifier::from_pem(&certificate)?;
let notification = client.verify_result2(body, &verifier)?;
println!("{:?}", notification.state());
Ok(())
}
```

Получите доверенный сертификат Robokassa заранее и переиспользуйте verifier.
Для DER-сертификата используйте `from_der`. SDK проверяет RS256 и соответствие
магазина. Срок действия и происхождение сертификата контролирует приложение.

`verify_result2` принимает исходное JSON-тело со строкой JWS. Если токен уже извлечён
из JSON, используйте `verify_result2_jws`. Проверку давности и учёт повторных
событий выполняйте перед изменением заказа.

## Способы оплаты и состояние операции

```rust,no_run
async fn example(client: &robokassa::Client) -> Result<(), Box<dyn std::error::Error>> {
use robokassa::{Culture, InvoiceId};

let methods = client.get_currencies(Some(Culture::Ru)).await?;
for method in methods.currencies() {
    println!("{:?}: {:?}", method.alias, method.name);
}

let operation = client.get_operation_state(InvoiceId::new(1001)?).await?;
println!("{:?}", operation.state.code);
Ok(())
}
```

Для `IncCurrLabel` используйте `Currency.alias`. `get_operation_state` возвращает
код операции, суммы и `op_key`. OpStateExt работает только в основном режиме.

DirectPayment готовит переход к конкретному способу оплаты:

```rust,no_run
fn example(client: &robokassa::Client) -> Result<(), Box<dyn std::error::Error>> {
use robokassa::direct_payment::{DirectPaymentMethod, DirectPaymentParameters, DirectPaymentRequest};

let parameters = DirectPaymentParameters::new("100.00".parse()?, DirectPaymentMethod::Sbp)
    .email("buyer@example.com");
let form = client.build_direct_payment_form(&DirectPaymentRequest::signed(parameters))?;
println!("{}", form.action());
Ok(())
}
```

Для существующего счёта используйте
`DirectPaymentRequest::from_invoice_url(&invoice.url, method)`.
Поддерживаются СБП, SberPay, Подели, ОТП, Яндекс Сплит и Мокка. Email обязателен
для всех вариантов, кроме Подели.

## Холдирование и рекуррентные списания

Первый платёж создаётся через `create_invoice` с нужным параметром
`additional_parameters` или через `PaymentRequest::step_by_step(true)` /
`PaymentRequest::recurring(true)`.

```rust,no_run
async fn example(client: &robokassa::Client) -> Result<(), Box<dyn std::error::Error>> {
use robokassa::{InvoiceId, holding::HoldConfirmRequest};

let invoice_id = InvoiceId::new(1001)?;
client.confirm_hold(&HoldConfirmRequest::new(invoice_id, "100.00".parse()?)).await?;
Ok(())
}
```

Для отмены холда используйте `client.cancel_hold(&HoldCancelRequest::new(invoice_id, amount))`.
Confirm и Cancel - альтернативные действия для операции в `HOLD`.
Уведомление о холде поступает на ResultURL2.

Дочернее рекуррентное списание:

```rust,no_run
async fn example(client: &robokassa::Client) -> Result<(), Box<dyn std::error::Error>> {
use robokassa::{InvoiceId, recurring::RecurringPaymentRequest};

let request = RecurringPaymentRequest::new(
    InvoiceId::new(1002)?, InvoiceId::new(1001)?, "100.00".parse()?,
);
client.create_recurring_payment(&request).await?;
Ok(())
}
```

Родительский счёт должен быть успешно оплачен с признаком рекуррентной серии.
Ответ создания дочерней операции проверяйте отдельно от результата списания.

## Оплата по сохранённой карте

```rust,no_run
fn example(client: &robokassa::Client, op_key: &str) -> Result<(), robokassa::Error> {
use robokassa::{InvoiceId, saved_card::{SavedCardPaymentRequest, SavedCardToken}};

let request = SavedCardPaymentRequest::new(SavedCardToken::new(op_key)?, "100.00".parse()?)
    .invoice_id(InvoiceId::new(1002)?)
    .description("Заказ №1002");
let form = client.build_saved_card_payment_form(&request)?;
Ok(())
}
```

`op_key` берётся из ResultURL2 или OpStateExt и хранится вместе с покупателем.
Этот сценарий открывает платёжную страницу для ввода CVV/CVC.

## Возвраты

```rust,no_run
async fn example(client: &robokassa::Client, op_key: &str) -> Result<(), Box<dyn std::error::Error>> {
use robokassa::refunds::CreateRefundRequest;

let request = CreateRefundRequest::partial(op_key, "25.00".parse()?);
let refund = client.create_refund(&request).await?;
let state = client.get_refund_state(refund.request_id).await?;
println!("{:?}", state.status);
Ok(())
}
```

Для полного возврата используйте `CreateRefundRequest::full(op_key)`.
Сохраните `request_id`: успешное создание заявки ещё не означает завершения возврата.

## Чеки

Чек при оплате передаётся через `PaymentRequest::receipt`:

```rust,no_run
fn example(client: &robokassa::Client) -> Result<(), Box<dyn std::error::Error>> {
use robokassa::{PaymentRequest, receipts::{PaymentReceipt, PaymentReceiptItem, ReceiptTax}};

let receipt = PaymentReceipt::new(vec![
    PaymentReceiptItem::new("Услуга", 1.into(), "100.00".parse()?, ReceiptTax::None),
]);
let request = PaymentRequest::new("100.00".parse()?).receipt(receipt);
let form = client.build_payment_form(&request)?;
Ok(())
}
```

`PaymentReceiptItem.sum` - сумма за всё количество. При её отсутствии используется
`cost × quantity`. Итоги должны совпадать с суммой оплаты или распределением `payments`.
SDK проверяет суммы и кодирует чек для подписи и передачи.

Для чеков после оплаты доступны:

| Операция | Типы и методы |
| --- | --- |
| Регистрация пакета | `FiscalReceipt`, `RegisterReceiptsRequest`, `register_receipts` |
| Получение чеков и фискальных данных | `ReceiptLocator`, `ListReceiptsRequest`, `list_receipts` |
| Второй чек полного расчёта | `SecondReceiptRequest`, `attach_second_receipt` |
| Статус второго чека | `get_second_receipt_status` |

`FiscalReceipt.op_id` - внутренний номер операции `OpId`, а не `InvId` магазина.
При регистрации сохраняйте `IdempotencyKey` и сопоставляйте каждый результат пакета
по `identifier` или ключу. Частичные ошибки возвращаются в `results`; завершение
фискализации проверяется по `ReceiptStatus`.

Для второго чека нужны новый номер счёта, номер исходного заказа, итоговый чек
и контакт покупателя. В `get_second_receipt_status` передаётся новый номер.
Фискальный чек возврата и денежный возврат выполняются разными запросами.

## SMS

```rust,no_run
async fn example(client: &robokassa::Client) -> Result<(), robokassa::ApiError> {
use robokassa::sms::SmsRequest;

let accepted = client.send_sms(&SmsRequest::new("79999999999", "Заказ готов к выдаче")).await?;
println!("{:?}", accepted.count);
Ok(())
}
```

Услуга должна быть подключена магазину. `count` - доступный остаток SMS после запроса.
Номер передаётся без плюса и разделителей, текст - до 128 символов.

## Ошибки и тестовый режим

Методы подготовки платежа и проверки уведомлений возвращают `robokassa::Error`.
Сетевые методы возвращают `robokassa::ApiError` с причиной ошибки, HTTP-статусом
или данными отказа сервиса. Прикладной отказ обрабатывается как ошибка и при HTTP 200.

```rust,no_run
async fn example(client: &robokassa::Client) -> Result<(), robokassa::ApiError> {
use robokassa::ApiError;

match client.get_currencies(None).await {
    Ok(methods) => println!("Доступно способов: {}", methods.currencies().count()),
    Err(ApiError::HttpStatus(status)) => eprintln!("HTTP {status}"),
    Err(error) => return Err(error),
}
Ok(())
}
```

SDK не повторяет запросы автоматически. После таймаута или обрыва связи сначала
сверьте результат операции. Ответы создания возврата, рекуррента, Confirm и Cancel
означают принятие запроса; окончательный статус получите отдельно.

OpStateExt, GetCurrencies, DirectPayment, CoFPayment, управление холдом, дочерние
рекуррентные списания, возвраты, SMS и сетевые API чеков требуют `Environment::Production`.
Для тестовых счетов используйте Invoice API с `Environment::Test`.

## Features

| Feature | Назначение |
| --- | --- |
| `http` | Включена по умолчанию: сетевые методы, API чеков и ResultURL2 |
| `receipt` | Модели чека и подготовка Receipt без сетевых зависимостей |
| Без default features | Платёжные ссылки, сохранённые карты, ResultURL и SuccessURL |

```toml
[dependencies]
robokassa = { version = "0.1", default-features = false, features = ["receipt"] }
```

## Примеры

Примеры в [examples](https://github.com/robokassa/sdk-rust/tree/main/examples):

- [payment_link](https://github.com/robokassa/sdk-rust/blob/main/examples/payment_link.rs) - платёжная ссылка
- [create_invoice](https://github.com/robokassa/sdk-rust/blob/main/examples/create_invoice.rs) - создание счёта
- [operation_state](https://github.com/robokassa/sdk-rust/blob/main/examples/operation_state.rs) - состояние операции

Примеры создания платежа используют `ROBOKASSA_LOGIN`, `ROBOKASSA_TEST_PASSWORD1`
и `ROBOKASSA_TEST_PASSWORD2`, алгоритм SHA-256. Пример статуса использует основную
пару `ROBOKASSA_PASSWORD1` / `ROBOKASSA_PASSWORD2` и `ROBOKASSA_INVOICE_ID`.
SDK не загружает переменные из `.env` автоматически.

## Проверка

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo test --locked --no-default-features
cargo test --locked --no-default-features --features receipt
cargo deny --locked --all-features check advisories licenses sources
cargo package --locked
```

## Лицензия

[MIT](https://github.com/robokassa/sdk-rust/blob/main/LICENSE).
