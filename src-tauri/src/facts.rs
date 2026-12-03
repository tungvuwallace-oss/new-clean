//! Slice 1 — lightweight, LLM-free fact extraction. Pulls money / date /
//! contract-number / percent values out of chunk text via regex so the app can
//! answer "how much / what amount" questions from EVIDENCE (traceable to a
//! chunk/page), never from an LLM guess. Regexes are compiled once.

use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq)]
pub enum FactType {
    Money,
    Date,
    ContractNo,
    Percent,
}

impl FactType {
    pub fn as_str(&self) -> &'static str {
        match self {
            FactType::Money => "money",
            FactType::Date => "date",
            FactType::ContractNo => "contract_no",
            FactType::Percent => "percent",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RawFact {
    pub fact_type: FactType,
    pub value_text: String,
    pub value_num: Option<f64>,
    pub currency: Option<String>,
}

struct Pats {
    money: Regex,
    percent: Regex,
    date: Regex,
    contract: Regex,
}

fn pats() -> &'static Pats {
    static P: OnceLock<Pats> = OnceLock::new();
    P.get_or_init(|| Pats {
        money: Regex::new(
            r"(?xi)(\$)?\s*(\d{1,3}(?:[.,]\d{3})*(?:[.,]\d+)?|\d+(?:[.,]\d+)?)\s*(tỷ|ty|triệu|trieu|nghìn|nghin|tr|k)?\s*(vnđ|vnd|đồng|dong|đ|usd|\$)?",
        )
        .unwrap(),
        percent: Regex::new(r"(?i)(\d+(?:[.,]\d+)?)\s*(%|phần trăm|phan tram)").unwrap(),
        date: Regex::new(
            r"(?xi)(\b\d{1,2}[/-]\d{1,2}[/-]\d{2,4}\b|\bngày\s+\d{1,2}\s+tháng\s+\d{1,2}(?:\s+năm\s+\d{2,4})?|\b\d{1,2}/\d{4}\b)",
        )
        .unwrap(),
        contract: Regex::new(
            r"(?xi)((?:hđ|hd|hợp\ đồng|số|no\.?)\s*[:\s]?\s*[A-Za-zĐ0-9_]*\d+[/_][0-9A-Za-zĐ/_.-]+|[A-Z]{2,}[_-][A-Z0-9]+[_-][0-9]+)",
        )
        .unwrap(),
    })
}

fn parse_vn_number(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.contains(',') {
        s.replace('.', "").replace(',', ".").parse().ok()
    } else {
        s.replace('.', "").parse().ok()
    }
}

/// Extract all recognizable facts from a piece of text.
pub fn extract_facts(text: &str) -> Vec<RawFact> {
    let p = pats();
    let mut out = Vec::new();

    for cap in p.money.captures_iter(text) {
        let dollar_pre = cap.get(1).is_some();
        let num_str = cap.get(2).map(|m| m.as_str()).unwrap_or("");
        let mult = cap.get(3).map(|m| m.as_str().to_lowercase());
        let cur = cap.get(4).map(|m| m.as_str().to_lowercase());
        // Require a money marker (multiplier or currency) so years/IDs aren't grabbed.
        if mult.is_none() && cur.is_none() && !dollar_pre {
            continue;
        }
        let base = match parse_vn_number(num_str) {
            Some(n) => n,
            None => continue,
        };
        let factor = match mult.as_deref() {
            Some("tỷ") | Some("ty") => 1e9,
            Some("triệu") | Some("trieu") | Some("tr") => 1e6,
            Some("nghìn") | Some("nghin") | Some("k") => 1e3,
            _ => 1.0,
        };
        let currency = if dollar_pre || cur.as_deref() == Some("usd") || cur.as_deref() == Some("$") {
            Some("USD".to_string())
        } else if cur.is_some() {
            Some("VND".to_string())
        } else {
            None
        };
        let val = base * factor;
        if val < 1.0 {
            continue;
        }
        out.push(RawFact {
            fact_type: FactType::Money,
            value_text: cap.get(0).unwrap().as_str().trim().to_string(),
            value_num: Some(val),
            currency,
        });
    }

    for cap in p.percent.captures_iter(text) {
        out.push(RawFact {
            fact_type: FactType::Percent,
            value_text: cap.get(0).unwrap().as_str().trim().to_string(),
            value_num: parse_vn_number(&cap[1]),
            currency: None,
        });
    }

    for cap in p.date.captures_iter(text) {
        out.push(RawFact {
            fact_type: FactType::Date,
            value_text: cap.get(0).unwrap().as_str().trim().to_string(),
            value_num: None,
            currency: None,
        });
    }

    for cap in p.contract.captures_iter(text) {
        out.push(RawFact {
            fact_type: FactType::ContractNo,
            value_text: cap.get(0).unwrap().as_str().trim().to_string(),
            value_num: None,
            currency: None,
        });
    }

    out
}
