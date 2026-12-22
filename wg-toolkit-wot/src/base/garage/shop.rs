//! The shop: prices, exchange rates and costs of the game, sent in answer to
//! `CMD_SYNC_SHOP` as a zlib-compressed pickled dict that the client keeps in its
//! persistent cache, and read through `Shop.py` and the GUI's `ShopRequester`.
//!
//! The constants are the EU server's, the items' prices those of the game's definitions.

use std::collections::BTreeSet;
use std::io;

use wgtk::pickle::{Global, Value};

use crate::game::item_prices::ItemPrices;
use crate::game::item_defs::NATIONS;

use super::account;


/// The shop's revision, `rev`: the client sends it with its purchases and sales, and is
/// answered `RES_SHOP_DESYNC` when it differs. The one revision the shop ever has.
pub const REVISION: i64 = 1;

/// The fraction of an item's price it sells for, `sellPriceFactor`. Our choice.
pub const SELL_PRICE_FACTOR: f64 = 0.5;

/// How many credits a gold is worth in the price of the other items, customization items
/// among them, `exchangeRate`: what they sell for. Our choice.
pub const EXCHANGE_RATE: i64 = 400;

/// How many credits a gold of the price of a shell or equipment is worth,
/// `exchangeRateForShellsAndEqs`: what a gold item bought for credits costs, and what it
/// sells for. Our choice.
pub const EXCHANGE_RATE_FOR_SHELLS_AND_EQS: i64 = 400;

/// What taking off an optional device that can't be costs, in gold, `paidRemovalCost`:
/// also the cost of the trophy devices, `paidTrophyBasicRemovalCost` and
/// `paidTrophyUpgradedRemovalCost`, and of the first level of modernized ones,
/// `paidModernized1RemovalCost`. Our choice.
pub const PAID_REMOVAL_GOLD: i64 = 10;

/// What taking off a deluxe optional device costs, in crystal, `paidDeluxeRemovalCost`.
/// Our choice.
pub const PAID_DELUXE_REMOVAL_CRYSTAL: i64 = 200;

/// What taking off a second level modernized optional device costs, in equipment coin,
/// `paidModernized2RemovalCost`. Our choice.
pub const PAID_MODERNIZED_2_REMOVAL_EQUIP_COIN: i64 = 50;

/// What taking off a third level modernized optional device costs, in equipment coin,
/// `paidModernized3RemovalCost`. Our choice.
pub const PAID_MODERNIZED_3_REMOVAL_EQUIP_COIN: i64 = 100;


/// The shop, as streamed.
#[derive(Debug)]
pub struct Shop {
    pub data: Vec<u8>,
}

impl Shop {

    pub fn new(prices: &ItemPrices) -> io::Result<Self> {
        Ok(Self { data: account::compress(&shop(prices))? })
    }

    /// If the client's cached shop, given by the `(len, crc32)` of its data, is this one.
    pub fn is_cached(&self, len: i64, crc32: i64) -> bool {
        len == self.data.len() as i64 && crc32 == i64::from(crc32fast::hash(&self.data) as i32)
    }

}

fn shop(prices: &ItemPrices) -> Value {

    let per_nation = |value: Value| Value::List(vec![value; NATIONS.len()]);
    let empty_set = || Value::Set(BTreeSet::new());

    let item_prices = Value::Dict(prices.prices.iter()
        .map(|(cd, price)| (Value::from(cd.to_int()), Value::dict([(price.currency, Value::from(price.amount))])))
        .collect());
    let item_prices = Value::object(Global::new("items", "ItemsPrices"), Value::dict([("_itemsPriceInfo", item_prices)]));
    let not_in_shop = Value::Set(prices.not_in_shop_descrs.iter().map(|cd| Value::from(cd.to_int())).collect());

    wgtk::pickle!({
        "rev": REVISION,
        "battlePassLevelCost": {"gold": 250},
        "berthsPrices": (16, 16, [300]),
        "camouflageCost": {0: (250, 1), 7: (25000, 0), 30: (100000, 0)},
        "changeRoleCost": 0,
        "clanCreationCost": 2500,
        "crystalExchangeRate": 200,
        "customRoleSlotChangeCost": {
            6: {"credits": 10000}, 7: {"credits": 25000}, 8: {"credits": 50000},
            9: {"credits": 100000}, 10: {"credits": 150000}, 11: {"credits": 200000},
        },
        "dailyXPFactor": 2,
        "defaults": {"goodies": {"prices": {}}, "items": {}},
        "dropSkillsCost": {
            0: {"credits": 0, "gold": 0, "recertificationForm": 0, "xpReuseFraction": 0.8},
            1: {"credits": 20000, "gold": 0, "recertificationForm": 0, "xpReuseFraction": 0.9},
            2: {"credits": 0, "gold": 200, "recertificationForm": 0, "xpReuseFraction": 1.0},
            3: {"credits": 0, "gold": 0, "recertificationForm": 1, "xpReuseFraction": 1.0},
            4: {"credits": 100000, "gold": 0, "recertificationForm": 0, "xpReuseFraction": 1.0},
        },
        "exchangeRate": EXCHANGE_RATE,
        "exchangeRateForShellsAndEqs": EXCHANGE_RATE_FOR_SHELLS_AND_EQS,
        "freeXPConversion": (25, 1),
        "freeXPToTManXPRate": 5,
        "goodies": {"goodies": {}, "notInShop": (empty_set()), "prices": {}},
        "isEnabledBuyingGoldEqsForCredits": true,
        "isEnabledBuyingGoldShellsForCredits": true,
        "items": {
            "camouflagePriceFactors": (per_nation(wgtk::pickle!({}))),
            "inscriptionGroupPriceFactors": (per_nation(wgtk::pickle!({}))),
            "itemPrices": item_prices,
            "notInShopCamouflages": (per_nation(empty_set())),
            "notInShopInscriptionGroups": (per_nation(empty_set())),
            "notInShopItems": not_in_shop,
            "notInShopPlayerEmblemGroups": (empty_set()),
            "notInShopProgressionLvlItems": {},
            "operationPrices": {},
            "playerEmblemGroupPriceFactors": {},
            "progressionLvlPrices": {},
            "vehicleCamouflagePriceFactors": {},
            "vehicleSellPriceFactors": {},
            "vehiclesNotToBuy": (empty_set()),
            "vehiclesRentPrices": {},
            "vehiclesToSellForGold": (empty_set()),
        },
        "paidDeluxeRemovalCost": {"crystal": PAID_DELUXE_REMOVAL_CRYSTAL},
        "paidModernized1RemovalCost": {"gold": PAID_REMOVAL_GOLD},
        "paidModernized2RemovalCost": {"equipCoin": PAID_MODERNIZED_2_REMOVAL_EQUIP_COIN},
        "paidModernized3RemovalCost": {"equipCoin": PAID_MODERNIZED_3_REMOVAL_EQUIP_COIN},
        "paidRemovalCost": {"gold": PAID_REMOVAL_GOLD},
        "paidTrophyBasicRemovalCost": {"gold": PAID_REMOVAL_GOLD},
        "paidTrophyUpgradedRemovalCost": {"gold": PAID_REMOVAL_GOLD},
        "playerEmblemCost": {0: (15, 1), 7: (1500, 0), 30: (6000, 0)},
        "playerInscriptionCost": {"nations": {}, 0: (15, 1), 7: (1500, 0), 30: (6000, 0)},
        "premiumCost": {1: 250, 3: 650, 7: 1250, 14: 1800, 30: 2500, 90: 7500, 180: 13500, 360: 24000},
        "restore_config": {
            "tankmen": {
                "creditsCost": 60000, "creditsDuration": 2764800, "freeDuration": 172800,
                "goldCost": 20, "goldDuration": 2764800, "limit": 100,
            },
            "vehicles": {"actionCooldown": 259200, "premiumDuration": 259200, "sellToRestoreFactor": 1.1},
        },
        "sellPriceFactor": SELL_PRICE_FACTOR,
        "slotsPrices": (12, [("credits", 250000)]),
        "specialPrices": {},
        "spgRedesignFeatures": {"markTargetAreaEnabled": true, "stunEnabled": true},
        "tankman": {
            "recruit": {"options": ({"credits": 0, "gold": 0, "xp": 0},)},
            "retrain": {"options": (
                {"discounts": {}, "skillsEfficiency": 0.3, "skillsEfficiencyWithRoleChange": (-1.0)},
                {"discounts": {"perk_0": 0.0, "perk_1": 0.5}, "skillsEfficiency": 0.6, "skillsEfficiencyWithRoleChange": 0.4},
                {"discounts": {"perk_0": 0.0, "perk_1": 0.5}, "skillsEfficiency": 1.0, "skillsEfficiencyWithRoleChange": 1.0},
            )},
        },
        "tankmanCost": (
            {"baseRoleLoss": 0.2, "classChangeRoleLoss": 0.2, "credits": 0, "gold": 0, "isPremium": false, "roleLevel": 50},
            {"baseRoleLoss": 0.1, "classChangeRoleLoss": 0.1, "credits": 20000, "gold": 0, "isPremium": false, "roleLevel": 75},
            {"baseRoleLoss": 0.0, "classChangeRoleLoss": 0.0, "credits": 0, "gold": 200, "isPremium": true, "roleLevel": 100},
        ),
        "winXPFactorMode": 0,
    })

}
