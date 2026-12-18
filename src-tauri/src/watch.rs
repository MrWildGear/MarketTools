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
    /// Someone has a better price, with no more units ahead of you than you have.
    Beaten,
    /// Undercut (or outbid) by more units than you have left: they will take
    /// the buyers (sellers) for longer.
    QtyUndercut,
    /// No book data (e.g. no structure access).
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    /// Status before the last change, None if it never changed while watched.
    pub previous_standing: Option<Standing>,
    /// Unix seconds of the last status change (or when first seen), 0 if unknown.
    pub status_changed_at: u64,
    /// Best Jita 4-4 sell and buy from other people, -1 if none or unknown.
    pub jita_sell: f64,
    pub jita_buy: f64,
    /// Packaged volume in m3, -1 if unknown.
    pub volume: f64,
    /// Buy orders: against buying in Jita and shipping here.
    pub vs_jita: Option<crate::shipping::JitaCompare>,
    /// Sell orders: keep it here, or move the stock to another market.
    pub relocation: Option<crate::relocate::Relocation>,
    /// Unix seconds of the market prices used when ESI failed and an earlier
    /// book was reused; 0 when the prices are current.
    #[serde(default)]
    pub prices_from: u64,
    /// Unix seconds when the order sold out (or the buy order filled); 0 while
    /// open. Sold-out orders stay listed for a while so you can relist.
    #[serde(default)]
    pub sold_out_at: u64,
    /// Left your open orders but order history (about hourly) has not yet
    /// confirmed it sold; it is dropped if it turns out cancelled or expired.
    #[serde(default)]
    pub closing: bool,
    /// Units others list at a better price than yours (0 when on top).
    #[serde(default)]
    pub units_ahead: i64,
}

impl Standing {
    /// Someone has a better price (either kind of undercut).
    pub fn is_beaten(self) -> bool {
        matches!(self, Standing::Beaten | Standing::QtyUndercut)
    }
}

/// Units other people list at a better price than `price` (cheaper sells,
/// higher buys) for the same type, side and location.
pub fn units_ahead(order: &Order, book: &[EsiOrder], mine: &HashSet<i64>, price: f64) -> i64 {
    book.iter()
        .filter(|o| {
            o.type_id == order.type_id
                && o.is_buy_order == order.is_buy_order
                && !mine.contains(&o.order_id)
                && if order.is_buy_order { o.price > price } else { o.price < price }
        })
        .map(|o| o.volume_remain)
        .sum()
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
        // Compare their stack ahead of you with what you still have to sell.
        if units_ahead(order, book, mine, price) > order.volume_remain {
            Standing::QtyUndercut
        } else {
            Standing::Beaten
        }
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
    /// Last known status of each order, for "recently changed".
    #[serde(default)]
    status: HashMap<i64, StatusMark>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct StatusMark {
    standing: Standing,
    previous: Option<Standing>,
    changed_at: u64,
}

impl WatchState {
    /// Fill each order's previous status and when it last changed. "Unknown"
    /// (no book this time) is not a change. Orders seen for the first time
    /// count as changed now, except on the very first check.
    pub fn track_status(&mut self, list: &mut [WatchedOrder], now: u64) {
        let first_check = self.status.is_empty();
        let mut next = HashMap::new();
        for w in list.iter_mut() {
            let mark = match self.status.get(&w.order_id) {
                None => StatusMark {
                    standing: w.standing,
                    previous: None,
                    changed_at: if first_check { 0 } else { now },
                },
                Some(m) if w.standing == Standing::Unknown || m.standing == w.standing => *m,
                Some(m) if m.standing == Standing::Unknown => StatusMark {
                    standing: w.standing,
                    ..*m
                },
                Some(m) => StatusMark {
                    standing: w.standing,
                    previous: Some(m.standing),
                    changed_at: now,
                },
            };
            w.previous_standing = mark.previous;
            w.status_changed_at = mark.changed_at;
            next.insert(w.order_id, mark);
        }
        self.status = next;
    }

    /// Orders that newly became beaten since the last check.
    pub fn newly_beaten<'a>(&mut self, list: &'a [WatchedOrder]) -> Vec<&'a WatchedOrder> {
        let mut out = Vec::new();
        let mut next = HashMap::new();
        for w in list {
            match w.standing {
                Standing::Beaten | Standing::QtyUndercut => {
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
            previous_standing: None,
            status_changed_at: 0,
            jita_sell: -1.0,
            jita_buy: -1.0,
            volume: -1.0,
            vs_jita: None,
            relocation: None,
            prices_from: 0,
            sold_out_at: 0,
            closing: false,
            units_ahead: 0,
        }
    }

    #[test]
    fn bigger_stack_ahead_is_a_quantity_undercut() {
        let mine = HashSet::from([1]);
        let mut big = book(2, 95.0, false);
        // You have 5 left. 5 ahead: plain beaten. 6 ahead: quantity undercut.
        big.volume_remain = 5;
        let b = vec![book(1, 100.0, false), big.clone()];
        assert_eq!(evaluate(&my_order(1, 100.0, false), &b, &mine).2, Standing::Beaten);
        let mut more = book(3, 99.0, false);
        more.volume_remain = 1;
        let b = vec![book(1, 100.0, false), big, more];
        assert_eq!(evaluate(&my_order(1, 100.0, false), &b, &mine).2, Standing::QtyUndercut);
        assert_eq!(units_ahead(&my_order(1, 100.0, false), &b, &mine, 100.0), 6);
        // Buy side: higher bids count.
        let mut bid = book(4, 60.0, true);
        bid.volume_remain = 9;
        let b = vec![book(1, 50.0, true), bid];
        assert_eq!(evaluate(&my_order(1, 50.0, true), &b, &mine).2, Standing::QtyUndercut);
    }

    #[test]
    fn quantity_undercut_alerts_once_like_beaten() {
        let mut st = WatchState::default();
        assert_eq!(st.newly_beaten(&[watched(1, Standing::QtyUndercut)]).len(), 1);
        assert!(st.newly_beaten(&[watched(1, Standing::Beaten)]).is_empty());
    }

    #[test]
    fn status_changes_are_tracked() {
        let mut state = WatchState::default();
        let mut list = vec![watched(1, Standing::Top)];
        state.track_status(&mut list, 100);
        // First check ever: nothing counts as a change.
        assert_eq!((list[0].previous_standing, list[0].status_changed_at), (None, 0));

        let mut list = vec![watched(1, Standing::Beaten), watched(2, Standing::Top)];
        state.track_status(&mut list, 200);
        assert_eq!(list[0].previous_standing, Some(Standing::Top));
        assert_eq!(list[0].status_changed_at, 200);
        // A new order counts as changed when first seen.
        assert_eq!((list[1].previous_standing, list[1].status_changed_at), (None, 200));

        // No book this time: keep the last change.
        let mut list = vec![watched(1, Standing::Unknown)];
        state.track_status(&mut list, 300);
        assert_eq!(list[0].status_changed_at, 200);
        // Same status as before the gap: still no new change.
        let mut list = vec![watched(1, Standing::Beaten)];
        state.track_status(&mut list, 400);
        assert_eq!((list[0].previous_standing, list[0].status_changed_at), (Some(Standing::Top), 200));

        let mut list = vec![watched(1, Standing::Top)];
        state.track_status(&mut list, 500);
        assert_eq!((list[0].previous_standing, list[0].status_changed_at), (Some(Standing::Beaten), 500));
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
