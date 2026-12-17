//! Contract alerts by diffing `/characters/{id}/contracts/` (cached ~5 min).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Contract {
    pub contract_id: i64,
    pub issuer_id: i64,
    #[serde(default)]
    pub assignee_id: i64,
    #[serde(default)]
    pub acceptor_id: i64,
    pub status: String,
    /// item_exchange, auction, courier, loan, unknown
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub price: f64,
    #[serde(default)]
    pub reward: f64,
    #[serde(default)]
    pub collateral: f64,
    #[serde(default)]
    pub volume: f64,
    #[serde(default)]
    pub start_location_id: Option<i64>,
    #[serde(default)]
    pub end_location_id: Option<i64>,
}

impl Contract {
    pub fn is_courier(&self) -> bool {
        self.kind == "courier"
    }

    pub fn kind_label(&self) -> &'static str {
        match self.kind.as_str() {
            "item_exchange" => "Item exchange",
            "auction" => "Auction",
            "courier" => "Courier",
            "loan" => "Loan",
            _ => "Contract",
        }
    }
}

fn is_finished(status: &str) -> bool {
    status.starts_with("finished")
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ContractSnapshot {
    pub initialized: bool,
    pub statuses: HashMap<i64, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ContractEvent {
    /// Someone assigned a contract to you.
    New(Contract),
    /// A contract you issued was accepted (courier picked up, or an
    /// item exchange completed).
    Accepted(Contract),
    /// A courier contract you issued or are hauling was delivered.
    Delivered(Contract),
    /// Failed or rejected.
    Failed(Contract),
}

impl ContractSnapshot {
    pub fn diff(&mut self, current: Vec<Contract>, me: i64) -> Vec<ContractEvent> {
        let mut events = Vec::new();
        let first = !self.initialized;
        self.initialized = true;

        for c in current {
            let prev = self.statuses.insert(c.contract_id, c.status.clone());
            if first || prev.as_deref() == Some(c.status.as_str()) {
                continue;
            }
            let mine = c.issuer_id == me;
            let hauling = c.acceptor_id == me && c.issuer_id != me;
            // A contract we've never seen that we issued started outstanding.
            let prev = prev.unwrap_or_else(|| {
                if mine {
                    "outstanding".to_string()
                } else {
                    String::new()
                }
            });

            match c.status.as_str() {
                "outstanding" if prev.is_empty() && c.assignee_id == me && !mine => {
                    events.push(ContractEvent::New(c))
                }
                "in_progress" if mine && prev == "outstanding" => {
                    events.push(ContractEvent::Accepted(c))
                }
                s if is_finished(s) && (mine || hauling) => {
                    if c.is_courier() {
                        events.push(ContractEvent::Delivered(c));
                    } else if mine {
                        events.push(ContractEvent::Accepted(c));
                    }
                }
                "failed" | "rejected" if mine || hauling => events.push(ContractEvent::Failed(c)),
                _ => {}
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: i64 = 100;

    fn c(id: i64, issuer: i64, assignee: i64, acceptor: i64, status: &str, kind: &str) -> Contract {
        Contract {
            contract_id: id,
            issuer_id: issuer,
            assignee_id: assignee,
            acceptor_id: acceptor,
            status: status.into(),
            kind: kind.into(),
            title: String::new(),
            price: 0.0,
            reward: 0.0,
            collateral: 0.0,
            volume: 0.0,
            start_location_id: None,
            end_location_id: None,
        }
    }

    fn started(list: Vec<Contract>) -> ContractSnapshot {
        let mut s = ContractSnapshot::default();
        assert!(s.diff(list, ME).is_empty());
        s
    }

    #[test]
    fn new_assigned_contract() {
        let mut s = started(vec![]);
        let e = s.diff(vec![c(1, 5, ME, 0, "outstanding", "item_exchange")], ME);
        assert!(matches!(e[..], [ContractEvent::New(_)]));
        // no repeat
        assert!(s.diff(vec![c(1, 5, ME, 0, "outstanding", "item_exchange")], ME).is_empty());
    }

    #[test]
    fn courier_accepted_then_delivered() {
        let mut s = started(vec![c(1, ME, 0, 0, "outstanding", "courier")]);
        let e = s.diff(vec![c(1, ME, 0, 7, "in_progress", "courier")], ME);
        assert!(matches!(e[..], [ContractEvent::Accepted(_)]));
        let e = s.diff(vec![c(1, ME, 0, 7, "finished", "courier")], ME);
        assert!(matches!(e[..], [ContractEvent::Delivered(_)]));
    }

    #[test]
    fn item_exchange_accepted() {
        let mut s = started(vec![c(1, ME, 0, 0, "outstanding", "item_exchange")]);
        let e = s.diff(vec![c(1, ME, 0, 7, "finished", "item_exchange")], ME);
        assert!(matches!(e[..], [ContractEvent::Accepted(_)]));
    }

    #[test]
    fn own_contract_created_and_accepted_between_polls() {
        let mut s = started(vec![]);
        let e = s.diff(vec![c(2, ME, 0, 7, "finished", "item_exchange")], ME);
        assert!(matches!(e[..], [ContractEvent::Accepted(_)]));
    }

    #[test]
    fn hauler_delivery_and_failure() {
        let mut s = started(vec![c(1, 5, ME, ME, "in_progress", "courier")]);
        let e = s.diff(vec![c(1, 5, ME, ME, "finished", "courier")], ME);
        assert!(matches!(e[..], [ContractEvent::Delivered(_)]));
        let mut s = started(vec![c(2, ME, 0, 7, "in_progress", "courier")]);
        let e = s.diff(vec![c(2, ME, 0, 7, "failed", "courier")], ME);
        assert!(matches!(e[..], [ContractEvent::Failed(_)]));
    }

    #[test]
    fn existing_contracts_on_first_poll_are_silent() {
        let s = started(vec![c(1, 5, ME, 0, "outstanding", "item_exchange")]);
        assert!(s.initialized);
    }

    #[test]
    fn other_peoples_public_contracts_ignored() {
        let mut s = started(vec![]);
        assert!(s.diff(vec![c(9, 5, 0, 0, "outstanding", "item_exchange")], ME).is_empty());
    }
}
