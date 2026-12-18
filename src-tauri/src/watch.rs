//! Watch list: where each of your open orders stands against the live market
//! book, and "you've been undercut / outbid" detection.

use crate::market_source::EsiOrder;
use crate::pricing;
use crate::sales::Order;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Standing {
    /// Your order has the best price.
    Top,
    /// Someone else has the same best price.
    Tied,
    /// Someone has a better price.
    Beaten,
    /// No book data (e.g. no structure access).
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchedOrder {
    pub order_id: i64,
    pub character_name: String,
    pub type_id: i64,
    pub type_name: String,
    pub location_id: i64,
    pub location_name: String,
    pub is_buy_order: bool,
    /// Your current price (from the live book when it's there).
    pub price: f64,
    pub volume_remain: i64,
    pub volume_total: i64,
    /// Best price among other people's orders, -1 if none.
    pub best_competitor: f64,
    pub standing: Standing,
    /// Price to retake the top spot, -1 if already on top or unknown.
    pub suggested: f64,
    pub error: Option<String>,
    /// Best Jita 4-4 sell and buy from other people, -1 if none or unknown.
    pub jita_sell: f64,
    pub jita_buy: f64,
    /// Packaged volume in m3, -1 if unknown.
    pub volume: f64,
}

/// Best (lowest) sell and (highest) buy for `type_id` in `book`, skipping
/// your own orders. -1 where there are none.
pub fn best_prices(book: &[EsiOrder], type_id: i64, mine: &HashSet<i64>) -> (f64, f64) {
    let others = book
        .iter()
        .filter(|o| o.type_id == type_id && !mine.contains(&o.order_id));
    let mut sell = -1.0f64;
    let mut buy = -1.0f64;
    for o in others {
        if o.is_buy_order {
            buy = buy.max(o.price);
        } else if sell < 0.0 || o.price < sell {
            sell = o.price;
        }
    }
    (sell, buy)
}

/// Compare one of your orders with the live book (same type and location).
/// `mine` holds every order ID across your characters, so alts don't count
/// as competition. Returns (your price, best competitor, standing, suggested).
pub fn evaluate(order: &Order, book: &[EsiOrder], mine: &HashSet<i64>) -> (f64, f64, Standing, f64) {
    // The book is fresher (~5 min) than your order list (~20 min).
    let price = book
        .iter()
        .find(|o| o.order_id == order.order_id)
        .map(|o| o.price)
        .unwrap_or(order.price);

    let rivals = book.iter().filter(|o| {
        o.type_id == order.type_id
            && o.is_buy_order == order.is_buy_order
            && !mine.contains(&o.order_id)
    });
    let best = if order.is_buy_order {
        rivals.map(|o| o.price).max_by(|a, b| a.total_cmp(b))
    } else {
        rivals.map(|o| o.price).min_by(|a, b| a.total_cmp(b))
    };
    let Some(best) = best else {
        return (price, -1.0, Standing::Top, -1.0);
    };

    let beaten = if order.is_buy_order { best > price } else { best < price };
    let standing = if beaten {
        Standing::Beaten
    } else if (best - price).abs() < 0.005 {
        Standing::Tied
    } else {
        Standing::Top
    };
    let suggested = match standing {
        Standing::Top | Standing::Unknown => -1.0,
        _ if order.is_buy_order => pricing::overbid(best).unwrap_or(-1.0),
        _ => pricing::undercut(best).unwrap_or(-1.0),
    };
    (price, best, standing, suggested)
}

/// Remembers which orders were already reported as beaten, so an undercut is
/// alerted once (and again only after you retake the top spot).
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct WatchState {
    beaten: HashMap<i64, f64>,
}

impl WatchState {
    /// Orders that newly became beaten since the last check.
    pub fn newly_beaten<'a>(&mut self, list: &'a [WatchedOrder]) -> Vec<&'a WatchedOrder> {
        let mut out = Vec::new();
        let mut next = HashMap::new();
        for w in list {
            match w.standing {
                Standing::Beaten => {
                    if !self.beaten.contains_key(&w.order_id) {
                        out.push(w);
                    }
                    next.insert(w.order_id, w.best_competitor);
                }
                // Keep the flag while we can't see the book, so a temporary
                // ESI error doesn't re-alert.
                Standing::Unknown => {
                    if let Some(p) = self.beaten.get(&w.order_id) {
                        next.insert(w.order_id, *p);
                    }
                }
                _ => {}
            }
        }
        self.beaten = next;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn my_order(id: i64, price: f64, buy: bool) -> Order {
        Order {
            order_id: id,
            type_id: 34,
            location_id: 1,
            price,
            volume_remain: 5,
            volume_total: 5,
            is_buy_order: buy,
        }
    }

    fn book(id: i64, price: f64, buy: bool) -> EsiOrder {
        EsiOrder {
            order_id: id,
            type_id: 34,
            location_id: 1,
            price,
            volume_remain: 1,
            is_buy_order: buy,
        }
    }

    fn watched(id: i64, standing: Standing) -> WatchedOrder {
        WatchedOrder {
            order_id: id,
            character_name: String::new(),
            type_id: 34,
            type_name: String::new(),
            location_id: 1,
            location_name: String::new(),
            is_buy_order: false,
            price: 100.0,
            volume_remain: 1,
            volume_total: 1,
            best_competitor: 90.0,
            standing,
            suggested: -1.0,
            error: None,
            jita_sell: -1.0,
            jita_buy: -1.0,
            volume: -1.0,
        }
    }

    #[test]
    fn jita_best_prices_skip_mine() {
        let orders = vec![
            book(1, 100.0, false),
            book(2, 120.0, false),
            book(3, 90.0, true),
            book(4, 95.0, true),
        ];
        assert_eq!(best_prices(&orders, 34, &HashSet::from([1, 4])), (120.0, 90.0));
        assert_eq!(best_prices(&orders, 35, &HashSet::new()), (-1.0, -1.0));
    }

    #[test]
    fn sell_undercut() {
        let mine = HashSet::from([1]);
        let b = vec![book(1, 100.0, false), book(2, 95.0, false), book(3, 80.0, true)];
        let (price, best, s, sug) = evaluate(&my_order(1, 100.0, false), &b, &mine);
        assert_eq!((price, best, s, sug), (100.0, 95.0, Standing::Beaten, 94.99));
    }

    #[test]
    fn sell_on_top_and_alts_ignored() {
        let mine = HashSet::from([1, 7]);
        let b = vec![book(1, 100.0, false), book(7, 90.0, false), book(2, 101.0, false)];
        let (_, best, s, _) = evaluate(&my_order(1, 100.0, false), &b, &mine);
        assert_eq!((best, s), (101.0, Standing::Top));
    }

    #[test]
    fn buy_outbid_uses_fresh_book_price() {
        let mine = HashSet::from([1]);
        // order list says 50 but the live book says we already moved to 61
        let b = vec![book(1, 61.0, true), book(2, 60.0, true)];
        let (price, _, s, _) = evaluate(&my_order(1, 50.0, true), &b, &mine);
        assert_eq!((price, s), (61.0, Standing::Top));
        let b = vec![book(1, 61.0, true), book(2, 62.0, true)];
        let (_, _, s, sug) = evaluate(&my_order(1, 50.0, true), &b, &mine);
        assert_eq!((s, sug), (Standing::Beaten, 62.01));
    }

    #[test]
    fn tie_and_no_rivals() {
        let mine = HashSet::from([1]);
        let (_, _, s, _) =
            evaluate(&my_order(1, 100.0, false), &[book(2, 100.0, false)], &mine);
        assert_eq!(s, Standing::Tied);
        let (_, best, s, _) = evaluate(&my_order(1, 100.0, false), &[], &mine);
        assert_eq!((best, s), (-1.0, Standing::Top));
    }

    #[test]
    fn alerts_once_per_undercut() {
        let mut st = WatchState::default();
        assert_eq!(st.newly_beaten(&[watched(1, Standing::Beaten)]).len(), 1);
        assert!(st.newly_beaten(&[watched(1, Standing::Beaten)]).is_empty());
        assert!(st.newly_beaten(&[watched(1, Standing::Unknown)]).is_empty());
        assert!(st.newly_beaten(&[watched(1, Standing::Beaten)]).is_empty());
        assert!(st.newly_beaten(&[watched(1, Standing::Top)]).is_empty());
        assert_eq!(st.newly_beaten(&[watched(1, Standing::Beaten)]).len(), 1);
    }
}
