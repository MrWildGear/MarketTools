//! Detect trades on your market orders by diffing `/characters/{id}/orders/`
//! snapshots. ESI caches that route for ~20 minutes, so alerts can lag by that.
//!
//! An order that disappears is looked up in order history (cached ~1 hour) to
//! tell "sold out" from "cancelled" or "expired"; until it shows up there it is
//! held as pending.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Give up waiting for order history after this long and report "closed".
const PENDING_TIMEOUT_SECS: u64 = 75 * 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Order {
    pub order_id: i64,
    pub type_id: i64,
    pub location_id: i64,
    pub price: f64,
    pub volume_remain: i64,
    pub volume_total: i64,
    /// ESI leaves this out for sell orders.
    #[serde(default)]
    pub is_buy_order: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HistoryOrder {
    pub order_id: i64,
    pub volume_remain: i64,
    /// "cancelled" or "expired" (filled orders end as expired with 0 left).
    pub state: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct OrderSnapshot {
    pub initialized: bool,
    pub orders: HashMap<i64, Order>,
    /// Orders that vanished, with the time we first noticed.
    pub pending: HashMap<i64, (Order, u64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OrderEvent {
    /// `quantity` units traded; `remaining` left on the order.
    Traded {
        order: Order,
        quantity: i64,
        remaining: i64,
    },
    /// Order left your open orders; history will say why (later).
    Vanished { order: Order },
    /// Order expired with stock left.
    Expired { order: Order },
    /// You cancelled the order (anything sold before is a Traded event).
    Cancelled { order: Order },
    /// Order is gone and history never told us why.
    ClosedUnknown { order: Order },
}

impl PartialEq for Order {
    fn eq(&self, other: &Self) -> bool {
        self.order_id == other.order_id && self.volume_remain == other.volume_remain
    }
}

impl OrderSnapshot {
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Update the snapshot with the current orders and return what happened.
    pub fn diff(
        &mut self,
        current: Vec<Order>,
        history: &HashMap<i64, HistoryOrder>,
        now: u64,
    ) -> Vec<OrderEvent> {
        let current: HashMap<i64, Order> = current.into_iter().map(|o| (o.order_id, o)).collect();
        let mut events = Vec::new();

        if !self.initialized {
            self.orders = current;
            self.initialized = true;
            return events;
        }

        for (id, order) in &current {
            if let Some(prev) = self.orders.get(id) {
                let sold = prev.volume_remain - order.volume_remain;
                if sold > 0 {
                    events.push(OrderEvent::Traded {
                        order: order.clone(),
                        quantity: sold,
                        remaining: order.volume_remain,
                    });
                }
            }
        }

        for (id, prev) in self.orders.drain() {
            if !current.contains_key(&id) && !self.pending.contains_key(&id) {
                events.push(OrderEvent::Vanished { order: prev.clone() });
                self.pending.insert(id, (prev, now));
            }
        }
        self.orders = current;

        let mut resolved = Vec::new();
        for (id, (order, since)) in &self.pending {
            if let Some(h) = history.get(id) {
                let sold = order.volume_remain - h.volume_remain;
                if sold > 0 {
                    // A cancelled or expired order can have stock left: not sold out.
                    events.push(OrderEvent::Traded {
                        order: order.clone(),
                        quantity: sold,
                        remaining: h.volume_remain,
                    });
                }
                if h.state == "expired" && h.volume_remain > 0 {
                    events.push(OrderEvent::Expired {
                        order: order.clone(),
                    });
                } else if h.state == "cancelled" && h.volume_remain > 0 {
                    events.push(OrderEvent::Cancelled {
                        order: order.clone(),
                    });
                }
                resolved.push(*id);
            } else if now.saturating_sub(*since) > PENDING_TIMEOUT_SECS {
                events.push(OrderEvent::ClosedUnknown {
                    order: order.clone(),
                });
                resolved.push(*id);
            }
        }
        for id in resolved {
            self.pending.remove(&id);
        }
        events
    }
}

/// Title and body for a trade alert, and whether the whole order is now done.
///
/// Every alert says how much of the stack has gone (`7 of 10 sold`); the one for
/// the last units says the stack sold out.
pub fn trade_message(
    order: &Order,
    quantity: i64,
    remaining: i64,
    item: &str,
    place: &str,
    isk: impl Fn(f64) -> String,
) -> (String, String, bool) {
    let total = order.volume_total.max(quantity + remaining);
    let done = total - remaining;
    let filled = remaining <= 0;
    let (verb, done_word) = if order.is_buy_order {
        ("Bought", "bought")
    } else {
        ("Sold", "sold")
    };
    let value = format!(
        "{quantity}× at {} = {}",
        isk(order.price),
        isk(order.price * quantity as f64)
    );
    if filled {
        let title = if order.is_buy_order {
            format!("Buy order filled: {total}× {item}")
        } else {
            format!("Sold out: {total}× {item}")
        };
        let progress = if quantity >= total {
            format!("All {total} {done_word} at once")
        } else {
            format!("Last {quantity} {done_word}, all {total} gone")
        };
        (title, format!("{value}\n{progress}\n{place}"), true)
    } else {
        // Out of what was still listed before this trade.
        let before = quantity + remaining;
        (
            format!("{verb} {quantity} of {before}× {item}"),
            format!("{value}\n{remaining} of {total} left ({done} {done_word})\n{place}"),
            false,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(id: i64, remain: i64) -> Order {
        Order {
            order_id: id,
            type_id: 29984,
            location_id: 1,
            price: 100.0,
            volume_remain: remain,
            volume_total: 10,
            is_buy_order: false,
        }
    }

    fn hist(id: i64, remain: i64, state: &str) -> HashMap<i64, HistoryOrder> {
        HashMap::from([(
            id,
            HistoryOrder {
                order_id: id,
                volume_remain: remain,
                state: state.into(),
            },
        )])
    }

    fn started(orders: Vec<Order>) -> OrderSnapshot {
        let mut s = OrderSnapshot::default();
        assert!(s.diff(orders, &HashMap::new(), 0).is_empty());
        s
    }

    #[test]
    fn first_poll_is_silent() {
        let s = started(vec![order(1, 10)]);
        assert!(s.initialized);
    }

    #[test]
    fn partial_sale() {
        let mut s = started(vec![order(1, 10)]);
        let e = s.diff(vec![order(1, 7)], &HashMap::new(), 60);
        assert_eq!(
            e,
            vec![OrderEvent::Traded {
                order: order(1, 7),
                quantity: 3,
                remaining: 7
            }]
        );
        assert!(s.diff(vec![order(1, 7)], &HashMap::new(), 120).is_empty());
    }

    #[test]
    fn sold_out_confirmed_by_history() {
        let mut s = started(vec![order(1, 4)]);
        // Leaving the open list is reported once, straight away.
        assert_eq!(
            s.diff(vec![], &HashMap::new(), 60),
            vec![OrderEvent::Vanished { order: order(1, 4) }]
        );
        assert!(s.diff(vec![], &HashMap::new(), 90).is_empty());
        assert!(s.has_pending());
        let e = s.diff(vec![], &hist(1, 0, "expired"), 120);
        assert_eq!(
            e,
            vec![OrderEvent::Traded {
                order: order(1, 4),
                quantity: 4,
                remaining: 0
            }]
        );
        assert!(!s.has_pending());
    }

    #[test]
    fn cancelled_reports_any_sale_without_calling_it_sold_out() {
        let mut s = started(vec![order(1, 4)]);
        s.diff(vec![], &HashMap::new(), 60);
        let e = s.diff(vec![], &hist(1, 4, "cancelled"), 120);
        assert!(matches!(e[..], [OrderEvent::Cancelled { .. }]));
        assert!(!s.has_pending());

        // 1 sold before cancelling with 3 left: a trade, not "sold out".
        let mut s = started(vec![order(1, 4)]);
        s.diff(vec![], &HashMap::new(), 60);
        let e = s.diff(vec![], &hist(1, 3, "cancelled"), 120);
        assert!(matches!(e[0], OrderEvent::Traded { quantity: 1, remaining: 3, .. }));
        assert!(matches!(e[1], OrderEvent::Cancelled { .. }));
    }

    #[test]
    fn expired_with_stock() {
        let mut s = started(vec![order(1, 4)]);
        s.diff(vec![], &HashMap::new(), 60);
        let e = s.diff(vec![], &hist(1, 3, "expired"), 120);
        assert_eq!(e.len(), 2);
        assert!(matches!(e[0], OrderEvent::Traded { quantity: 1, .. }));
        assert!(matches!(e[1], OrderEvent::Expired { .. }));
    }

    #[test]
    fn trade_message_partial_and_filled() {
        let isk = |v: f64| format!("{v}");
        let (t, b, f) = trade_message(&order(1, 7), 3, 7, "X", "Jita", isk);
        assert_eq!(t, "Sold 3 of 10× X");
        assert!(b.contains("7 of 10 left (3 sold)"));
        // A later trade counts against what was left, not the whole stack.
        let (t, b, _) = trade_message(&order(1, 4), 3, 4, "X", "Jita", isk);
        assert_eq!(t, "Sold 3 of 7× X");
        assert!(b.contains("4 of 10 left (6 sold)"));
        assert!(!f);
        let (t, b, f) = trade_message(&order(1, 4), 4, 0, "X", "Jita", isk);
        assert_eq!(t, "Sold out: 10× X");
        assert!(b.contains("Last 4 sold, all 10 gone"));
        assert!(f);
        let (_, b, _) = trade_message(&order(1, 10), 10, 0, "X", "Jita", isk);
        assert!(b.contains("All 10 sold at once"));
    }

    #[test]
    fn unknown_close_after_timeout() {
        let mut s = started(vec![order(1, 4)]);
        s.diff(vec![], &HashMap::new(), 60);
        assert!(s.diff(vec![], &HashMap::new(), 60 + 60 * 60).is_empty());
        let e = s.diff(vec![], &HashMap::new(), 60 + PENDING_TIMEOUT_SECS + 1);
        assert!(matches!(e[0], OrderEvent::ClosedUnknown { .. }));
    }
}
