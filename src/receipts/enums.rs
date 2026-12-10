use serde::{Deserialize, Serialize};

/// система налогообложения API чеков
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum TaxScheme {
    /// значение `Osn` из справочника Robokassa
    Osn = 0,
    /// значение `UsnIncome` из справочника Robokassa
    UsnIncome = 1,
    /// значение `UsnIncomeOutcome` из справочника Robokassa
    UsnIncomeOutcome = 2,
    /// значение `Envd` из справочника Robokassa
    Envd = 3,
    /// значение `Esn` из справочника Robokassa
    Esn = 4,
    /// значение `Patent` из справочника Robokassa
    Patent = 5,
    /// значение `AusnIncome` из справочника Robokassa
    AusnIncome = 6,
    /// значение `AusnIncomeOutcome` из справочника Robokassa
    AusnIncomeOutcome = 7,
}

impl TaxScheme {
    /// возвращает числовой код справочника
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// ставка НДС API чеков
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum VatType {
    /// значение `None` из справочника Robokassa
    None = 0,
    /// значение `Vat0` из справочника Robokassa
    Vat0 = 1,
    /// значение `Vat10` из справочника Robokassa
    Vat10 = 2,
    /// значение `Vat18` из справочника Robokassa
    Vat18 = 3,
    /// значение `Vat110` из справочника Robokassa
    Vat110 = 4,
    /// значение `Vat118` из справочника Robokassa
    Vat118 = 5,
    /// значение `Vat20` из справочника Robokassa
    Vat20 = 6,
    /// значение `Vat120` из справочника Robokassa
    Vat120 = 7,
    /// значение `Vat12` из справочника Robokassa
    Vat12 = 8,
    /// значение `Vat8` из справочника Robokassa
    Vat8 = 9,
    /// значение `Vat5` из справочника Robokassa
    Vat5 = 10,
    /// значение `Vat105` из справочника Robokassa
    Vat105 = 11,
    /// значение `Vat7` из справочника Robokassa
    Vat7 = 12,
    /// значение `Vat107` из справочника Robokassa
    Vat107 = 13,
    /// значение `Vat22` из справочника Robokassa
    Vat22 = 14,
    /// значение `Vat122` из справочника Robokassa
    Vat122 = 15,
}

impl VatType {
    /// возвращает числовой код справочника
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// тип фискального чека
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum ReceiptType {
    /// значение `Sell` из справочника Robokassa
    Sell = 1,
    /// значение `SellRefund` из справочника Robokassa
    SellRefund = 2,
    /// значение `SellCorrection` из справочника Robokassa
    SellCorrection = 3,
    /// значение `Buy` из справочника Robokassa
    Buy = 4,
    /// значение `BuyRefund` из справочника Robokassa
    BuyRefund = 5,
    /// значение `BuyCorrection` из справочника Robokassa
    BuyCorrection = 6,
    /// значение `SellRefundCorrection` из справочника Robokassa
    SellRefundCorrection = 7,
    /// значение `BuyRefundCorrection` из справочника Robokassa
    BuyRefundCorrection = 8,
}

impl ReceiptType {
    /// возвращает числовой код справочника
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// признак способа расчёта
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum FiscalPaymentMethod {
    /// значение `FullPrepayment` из справочника Robokassa
    FullPrepayment = 0,
    /// значение `Prepayment` из справочника Robokassa
    Prepayment = 1,
    /// значение `Advance` из справочника Robokassa
    Advance = 2,
    /// значение `FullPayment` из справочника Robokassa
    FullPayment = 3,
    /// значение `PartialPayment` из справочника Robokassa
    PartialPayment = 4,
    /// значение `Credit` из справочника Robokassa
    Credit = 5,
    /// значение `CreditPayment` из справочника Robokassa
    CreditPayment = 6,
}

impl FiscalPaymentMethod {
    /// возвращает числовой код справочника
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// признак предмета расчёта
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum FiscalPaymentObject {
    /// значение `Commodity` из справочника Robokassa
    Commodity = 0,
    /// значение `Excise` из справочника Robokassa
    Excise = 1,
    /// значение `Job` из справочника Robokassa
    Job = 2,
    /// значение `Service` из справочника Robokassa
    Service = 3,
    /// значение `GamblingBet` из справочника Robokassa
    GamblingBet = 4,
    /// значение `GamblingPrize` из справочника Robokassa
    GamblingPrize = 5,
    /// значение `Lottery` из справочника Robokassa
    Lottery = 6,
    /// значение `LotteryPrize` из справочника Robokassa
    LotteryPrize = 7,
    /// значение `IntellectualActivity` из справочника Robokassa
    IntellectualActivity = 8,
    /// значение `Payment` из справочника Robokassa
    Payment = 9,
    /// значение `AgentCommission` из справочника Robokassa
    AgentCommission = 10,
    /// значение `Composite` из справочника Robokassa
    Composite = 11,
    /// значение `Another` из справочника Robokassa
    Another = 12,
    /// значение `PropertyRight` из справочника Robokassa
    PropertyRight = 13,
    /// значение `NonOperatingGain` из справочника Robokassa
    NonOperatingGain = 14,
    /// значение `InsurancePremium` из справочника Robokassa
    InsurancePremium = 15,
    /// значение `SalesTax` из справочника Robokassa
    SalesTax = 16,
    /// значение `ResortFee` из справочника Robokassa
    ResortFee = 17,
    /// значение `TovarMark` из справочника Robokassa
    TovarMark = 33,
}

impl FiscalPaymentObject {
    /// возвращает числовой код справочника
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// тип принятого платежа
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum FiscalPaymentType {
    /// значение `Cash` из справочника Robokassa
    Cash = 0,
    /// значение `Cashless` из справочника Robokassa
    Cashless = 1,
    /// значение `Advance` из справочника Robokassa
    Advance = 2,
    /// значение `Credit` из справочника Robokassa
    Credit = 3,
    /// значение `Another` из справочника Robokassa
    Another = 4,
    /// значение `Extended5` из справочника Robokassa
    Extended5 = 5,
    /// значение `Extended6` из справочника Robokassa
    Extended6 = 6,
    /// значение `Extended7` из справочника Robokassa
    Extended7 = 7,
    /// значение `Extended8` из справочника Robokassa
    Extended8 = 8,
    /// значение `Extended9` из справочника Robokassa
    Extended9 = 9,
}

impl FiscalPaymentType {
    /// возвращает числовой код справочника
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// тип коррекции
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum CorrectionType {
    /// значение `Self` из справочника Robokassa
    #[serde(rename = "Self")]
    SelfCorrection = 1,
    /// значение `Instruction` из справочника Robokassa
    Instruction = 2,
}

impl CorrectionType {
    /// возвращает числовой код справочника
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// признак агента
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum AgentType {
    /// значение `BankPayingAgent` из справочника Robokassa
    BankPayingAgent = 0,
    /// значение `BankPayingSubagent` из справочника Robokassa
    BankPayingSubagent = 1,
    /// значение `PayingAgent` из справочника Robokassa
    PayingAgent = 2,
    /// значение `PayingSubagent` из справочника Robokassa
    PayingSubagent = 3,
    /// значение `Attorney` из справочника Robokassa
    Attorney = 4,
    /// значение `CommissionAgent` из справочника Robokassa
    CommissionAgent = 5,
    /// значение `Another` из справочника Robokassa
    Another = 6,
}

impl AgentType {
    /// возвращает числовой код справочника
    pub fn code(self) -> u8 {
        self as u8
    }
}
