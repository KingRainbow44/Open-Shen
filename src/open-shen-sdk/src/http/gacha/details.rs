//! The wish details page behind a banner's `gacha_prob_url`: rates and items from the pack.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Html;
use axum::routing::get;
use open_shen_resources::{
    GachaBannerRow, GachaItemParentType, GachaPoolRow, GachaProbRuleRow, Lang, ResourcePack,
};
use open_shen_types::ItemId;
use serde::Deserialize;

use crate::http::gacha::items::{item_label, name_cell, name_text, page_lang};

const PAGE: &str = include_str!("../../../static/pages/gacha_details.html");
pub(crate) const PAGE_FILE: &str = "gacha_details.html";
const NO_PACK: &str = "Wish details are unavailable on this server.";
const NO_BANNER: &str = "This wish is not available.";

/// The client appends the history page's query too, and only these fields are read.
#[derive(Deserialize)]
pub struct DetailsQuery {
    #[serde(default)]
    pub banner: String,
    #[serde(default)]
    pub lang: String,
    /// The game's `{up5}`: the up items after a calendar entry's overrides.
    #[serde(default)]
    pub up5: String,
    #[serde(default)]
    pub up4: String,
}

/// Up items a url carries.
///
/// An empty list keeps the row's.
struct UpOverrides {
    five: Vec<ItemId>,
    four: Vec<ItemId>,
}

impl UpOverrides {
    fn items<'a>(&'a self, rarity: GachaItemParentType, row: &'a [ItemId]) -> &'a [ItemId] {
        let listed = match rarity {
            GachaItemParentType::S5 => &self.five,
            GachaItemParentType::S4 => &self.four,
            GachaItemParentType::S3 => return row,
        };
        if listed.is_empty() { row } else { listed }
    }
}

/// `GET /gacha/details`.
///
/// Needs no authkey, since nothing on it is the player's.
#[derive(Clone)]
pub struct DetailsPage {
    pack: Option<Arc<ResourcePack>>,
    page: Arc<str>,
}

impl DetailsPage {
    /// `page` replaces the compiled-in template when given.
    pub fn new(pack: Option<Arc<ResourcePack>>, page: Option<&str>) -> Self {
        Self { pack, page: page.unwrap_or(PAGE).into() }
    }

    pub fn router(self) -> Router {
        Router::new()
            .route("/gacha/details", get(details))
            .with_state(self)
    }

    fn message(&self, status: StatusCode, message: &str) -> (StatusCode, Html<String>) {
        (status, Html(render(&self.page, message, "", "")))
    }
}

fn render(page: &str, message: &str, rates: &str, items: &str) -> String {
    page.replace("{{message}}", message)
        .replace("{{rates}}", rates)
        .replace("{{items}}", items)
}

/// `,`-joined ids up to the first other character, as `banner_id` reads one.
pub(crate) fn item_ids(raw: &str) -> Vec<ItemId> {
    let listed = raw
        .split(|character: char| !character.is_ascii_digit() && character != ',')
        .next()
        .unwrap_or_default();
    let ids = listed.split(',').filter_map(|id| id.parse().ok());

    ids.map(ItemId).collect()
}

/// Its leading digits, in case the client appends its own query after a second `?`.
pub(crate) fn banner_id(raw: &str) -> Option<u32> {
    let digits = raw
        .split(|character: char| !character.is_ascii_digit())
        .next()?;
    digits.parse().ok()
}

/// Ten-thousandths as a percentage with three decimals: 75 is `0.750%`.
pub(crate) fn percent(ten_thousandths: u32) -> String {
    let (whole, hundredths) = (ten_thousandths / 100, ten_thousandths % 100);
    format!("{whole}.{:03}%", hundredths * 10)
}

const fn stars(rarity: GachaItemParentType) -> u8 {
    match rarity {
        GachaItemParentType::S5 => 5,
        GachaItemParentType::S4 => 4,
        GachaItemParentType::S3 => 3,
    }
}

/// One row per rarity: its item types' summed rate, the promotional items and their share.
fn rates(
    pack: &ResourcePack,
    banner: &GachaBannerRow,
    rule: &GachaProbRuleRow,
    overrides: &UpOverrides,
    lang: Lang,
) -> String {
    let mut rows = Vec::new();
    for rarity in GachaItemParentType::ALL {
        let item_types = rule.item_types.iter();
        let item_types = item_types.filter(|row| row.item_type.rarity() == rarity);
        let Some(base) = item_types
            .map(|row| row.base)
            .reduce(|sum, base| sum + base)
        else {
            continue;
        };

        let (stars, base) = (stars(rarity), percent(base));
        // The up chance is in thousandths, as the 3.4 database held it.
        let (names, share) = match banner.up.iter().find(|up| up.rarity == rarity) {
            Some(up) => {
                let items = overrides.items(rarity, &up.items);
                (up_names(pack, items, lang), percent(up.prob * 10))
            }
            None => (String::new(), String::new()),
        };

        rows.push(format!(
            "<tr><td>{stars}-Star</td><td>{base}</td><td>{names}</td><td>{share}</td></tr>"
        ));
    }

    rows.join("\n")
}

fn up_names(pack: &ResourcePack, items: &[ItemId], lang: Lang) -> String {
    let name = |&item: &ItemId| name_text(&item_label(Some(pack), item, lang));
    items.iter().map(name).collect::<Vec<_>>().join(", ")
}

/// One table per rarity, five stars first, each pool item in pool order.
fn items(pack: &ResourcePack, pool: &[GachaPoolRow], lang: Lang) -> String {
    let mut sections = Vec::new();
    for rarity in GachaItemParentType::ALL {
        let mut rows = Vec::new();
        for row in pool.iter().filter(|row| row.item_type.rarity() == rarity) {
            let label = item_label(Some(pack), row.item_id, lang);
            let kind = label.kind.map_or("", |kind| kind.label());
            rows.push(format!("<tr><td>{kind}</td>{}</tr>", name_cell(&label)));
        }
        if rows.is_empty() {
            continue;
        }

        let (stars, rows) = (stars(rarity), rows.join("\n"));
        sections.push(format!(
            "<h2>{stars}-Star Items</h2>\n<table>\n\
             <thead><tr><th>Item Type</th><th>Item Name</th></tr></thead>\n\
             <tbody>\n{rows}\n</tbody>\n</table>"
        ));
    }

    sections.join("\n")
}

async fn details(
    State(details): State<DetailsPage>,
    Query(query): Query<DetailsQuery>,
) -> (StatusCode, Html<String>) {
    let Some(pack) = details.pack.as_deref() else {
        return details.message(StatusCode::OK, NO_PACK);
    };

    let gacha = pack.gacha();
    let banner = banner_id(&query.banner).and_then(|id| gacha.banners.get(id));
    let rule = banner.and_then(|banner| gacha.prob_rules.get(banner.prob_rule_id));
    let (Some(banner), Some(rule)) = (banner, rule) else {
        return details.message(StatusCode::NOT_FOUND, NO_BANNER);
    };

    let lang = page_lang(&query.lang);
    let pool = gacha.pools.get(banner.pool_id);
    let overrides = UpOverrides {
        five: item_ids(&query.up5),
        four: item_ids(&query.up4),
    };

    let page = render(
        &details.page,
        "",
        &rates(pack, banner, rule, &overrides, lang),
        &items(pack, pool, lang),
    );

    (StatusCode::OK, Html(page))
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use open_shen_resources::{GachaTables, MultiTable, Table};
    use tower::ServiceExt;

    use super::*;
    use crate::http::gacha::items::fixtures::{AMOS_BOW, COOL_STEEL, NOELLE, VENTI, test_pack};

    const BANNER: u32 = 19;
    const TEMPLATE: &str = "{{message}}|{{rates}}|{{items}}";

    /// Banner 19: Venti up at five stars, Noelle at four, over a pool of all four test items.
    fn gacha_pack() -> ResourcePack {
        let banner: GachaBannerRow = serde_json::from_str(&format!(
            r#"{{ "id": {BANNER}, "gachaType": "GACHA_TYPE_ACTIVITY_AVATAR", "gachaSortId": 1,
                "costItemId": 223, "costItemNum": 1, "gachaPoolId": {BANNER},
                "gachaProbRuleId": 2,
                "gachaUpConfig": [
                    {{ "itemParentType": "GACHA_ITEM_PARENT_S5", "prob": 500,
                       "itemList": [{VENTI}] }},
                    {{ "itemParentType": "GACHA_ITEM_PARENT_S4", "prob": 500,
                       "itemList": [{NOELLE}] }} ],
                "gachaRuleConfig": [], "displayUp4ItemList": [], "gachaPrefabPath": "",
                "gachaPreviewPrefabPath": "", "titleTextmap": "", "gachaRecordUrl": "",
                "gachaProbUrl": "" }}"#
        ))
        .unwrap();
        let item_type = |item_type: &str, base: u32| {
            format!(
                r#"{{ "gachaItemType": "{item_type}", "roundTablePriority": 1, "baseProb": {base},
                    "isGuaranteed": false, "startGuaranteeCount": 0, "incGuaranteeProb": 0 }}"#
            )
        };
        let item_types = [
            item_type("GACHA_ITEM_AVATAR_S5", 40),
            item_type("GACHA_ITEM_WEAPON_S5", 40),
            item_type("GACHA_ITEM_AVATAR_S4", 510),
            item_type("GACHA_ITEM_WEAPON_S3", 9410),
        ];
        let rule = format!(
            r#"{{ "gachaProbRuleId": 2, "itemTypes": [{}] }}"#,
            item_types.join(", ")
        );
        let rule: GachaProbRuleRow = serde_json::from_str(&rule).unwrap();
        let pool_row = |item_id: u32, item_type: &str| {
            let row = format!(
                r#"{{ "poolId": {BANNER}, "itemId": {item_id}, "itemType": "{item_type}",
                    "weight": 1 }}"#
            );
            serde_json::from_str::<GachaPoolRow>(&row).unwrap()
        };
        let pool = vec![
            pool_row(VENTI, "GACHA_ITEM_AVATAR_S5"),
            pool_row(AMOS_BOW, "GACHA_ITEM_WEAPON_S5"),
            pool_row(NOELLE, "GACHA_ITEM_AVATAR_S4"),
            pool_row(COOL_STEEL, "GACHA_ITEM_WEAPON_S3"),
        ];
        let tables = GachaTables {
            banners: Table::from_rows("banners", vec![banner]).unwrap(),
            pools: MultiTable::from_rows("pools", pool),
            prob_rules: Table::from_rows("rules", vec![rule]).unwrap(),
            ..GachaTables::default()
        };

        let mut pack = test_pack();
        pack.set_gacha(tables);
        pack
    }

    async fn get(pack: Option<ResourcePack>, query: &str) -> (StatusCode, String) {
        let page = DetailsPage::new(pack.map(Arc::new), Some(TEMPLATE));
        let request = Request::get(format!("/gacha/details?{query}"))
            .body(Body::empty())
            .unwrap();
        let response = page.router().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[test]
    fn percent_shows_ten_thousandths_with_three_decimals() {
        assert_eq!(percent(75), "0.750%");
        assert_eq!(percent(1), "0.010%");
        assert_eq!(percent(5000), "50.000%");
        assert_eq!(percent(9415), "94.150%");
    }

    #[test]
    fn a_banner_query_with_a_second_question_mark_reads_its_digits() {
        assert_eq!(banner_id("19"), Some(19));
        assert_eq!(banner_id("19?authkey=x&lang=en"), Some(19));
        assert_eq!(banner_id(""), None);
        assert_eq!(banner_id("x19"), None);
    }

    #[test]
    fn the_compiled_in_page_has_every_placeholder() {
        for placeholder in ["{{message}}", "{{rates}}", "{{items}}"] {
            assert!(PAGE.contains(placeholder), "{placeholder}");
        }
    }

    #[tokio::test]
    async fn the_details_page_lists_up_items_and_the_pool_by_rarity() {
        let (status, body) = get(Some(gacha_pack()), &format!("banner={BANNER}&lang=en-us")).await;

        assert_eq!(status, StatusCode::OK);
        let rates = [
            "<tr><td>5-Star</td><td>0.800%</td><td>Venti (5-Star)</td><td>50.000%</td></tr>",
            "<tr><td>4-Star</td><td>5.100%</td><td>Noelle (4-Star)</td><td>50.000%</td></tr>",
            "<tr><td>3-Star</td><td>94.100%</td><td></td><td></td></tr>",
        ];
        let five = "<tr><td>Character</td><td class=\"rank-5\">Venti (5-Star)</td></tr>\n\
                    <tr><td>Weapon</td><td class=\"rank-5\">Amos&#39; Bow (5-Star)</td></tr>";
        let four = "<tr><td>Character</td><td class=\"rank-4\">Noelle (4-Star)</td></tr>";
        let three = "<tr><td>Weapon</td><td class=\"rank-3\">Cool Steel</td></tr>";
        let (message, rest) = body.split_once('|').unwrap();
        let (rates_html, items_html) = rest.split_once('|').unwrap();
        assert_eq!(message, "");
        assert_eq!(rates_html, rates.join("\n"));
        let order: Vec<usize> = [
            "5-Star Items",
            five,
            "4-Star Items",
            four,
            "3-Star Items",
            three,
        ]
        .iter()
        .map(|part| {
            items_html
                .find(part)
                .unwrap_or_else(|| panic!("{part}: {items_html}"))
        })
        .collect();
        assert!(order.is_sorted(), "{items_html}");
    }

    #[tokio::test]
    async fn the_url_s_up_lists_replace_the_row_s() {
        let query = format!("banner={BANNER}&up5={AMOS_BOW}&up4={NOELLE},{COOL_STEEL}?authkey=x");

        let (_, body) = get(Some(gacha_pack()), &query).await;

        let five = "<td>Amos&#39; Bow (5-Star)</td><td>50.000%</td>";
        let four = "<td>Noelle (4-Star), Cool Steel</td><td>50.000%</td>";
        assert!(body.contains(five), "{body}");
        assert!(body.contains(four), "{body}");
    }

    #[test]
    fn an_up_list_query_reads_ids_up_to_the_first_stray_character() {
        assert_eq!(item_ids("1,22,333"), [ItemId(1), ItemId(22), ItemId(333)]);
        assert_eq!(item_ids("1,22?authkey=x"), [ItemId(1), ItemId(22)]);
        assert!(item_ids("").is_empty());
        assert!(item_ids("x1").is_empty());
    }

    #[tokio::test]
    async fn the_details_page_without_a_pack_says_unavailable() {
        let (status, body) = get(None, &format!("banner={BANNER}")).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, format!("{NO_PACK}||"));
    }

    #[tokio::test]
    async fn an_unknown_banner_renders_not_available() {
        let (status, body) = get(Some(gacha_pack()), "banner=404").await;
        let (missing, _) = get(Some(gacha_pack()), "").await;

        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, format!("{NO_BANNER}||"));
        assert_eq!(missing, StatusCode::NOT_FOUND);
    }
}
