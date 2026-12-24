//! The heading of plugins' toasts on Java.
//!
//! Java has no toast of its own for servers. The one it shows for an advancement has a heading
//! that hangs on the advancement's kind alone, and that the client looks up among its texts:
//! "Advancement Made!", "Goal Reached!". So the Java pack has another text for goals, and the
//! toasts of plugins come as goals to whoever has the pack. A true goal's toast comes as any other
//! advancement's there (`java::conn::plugin_screen`).

use std::collections::BTreeMap;

/// The call of the plugin API that shows one.
pub const CALL: &str = "show-toast";
/// What the client looks up for a goal.
const KEY: &str = "advancements.toast.goal";
const ENGLISH: &str = "Notice";

/// The heading by tongue (`de` of `de_at`) or language.
const HEADINGS: [(&str, &str); 26] = [
    ("bg", "Известие"),
    ("ca", "Avís"),
    ("cs", "Oznámení"),
    ("da", "Besked"),
    ("de", "Hinweis"),
    ("el", "Ειδοποίηση"),
    ("es", "Aviso"),
    ("fi", "Ilmoitus"),
    ("fr", "Avis"),
    ("hu", "Értesítés"),
    ("id", "Pemberitahuan"),
    ("it", "Avviso"),
    ("ja", "お知らせ"),
    ("ko", "알림"),
    ("nl", "Melding"),
    ("no", "Melding"),
    ("pl", "Powiadomienie"),
    ("pt", "Aviso"),
    ("ro", "Notificare"),
    ("ru", "Уведомление"),
    ("sk", "Oznámenie"),
    ("sv", "Meddelande"),
    ("tr", "Bildirim"),
    ("uk", "Сповіщення"),
    ("vi", "Thông báo"),
    ("zh", "通知"),
];

/// The languages of Java's game (26.4). One that is not here keeps its own text for a goal.
const LANGUAGES: &str = "\
    af_za ar_sa ast_es az_az ba_ru bar be_by be_latn bg_bg br_fr brb bs_ba ca_es cbk_zam cs_cz cv_cu cy_gb da_dk de_at de_ch de_de el_gr en_au \
    en_ca en_gb en_nz en_pt en_ud en_us enp enws eo_uy es_ar es_cl es_ec es_es es_mx es_uy es_ve esan et_ee eu_es fa_ir fi_fi fil_ph fo_fo \
    fr_ca fr_ch fr_fr fra_de fur_it fy_nl ga_ie gd_gb gl_es go_fr got_de hal_ua haw_us he_il hi_in hn_no hr_hr hu_hu hy_am id_id ig_ng io_en \
    is_is isv it_it ja_jp jbo_en jv_id ka_ge kk_kz kn_in ko_kr ksh kw_gb ky_kg la_la lb_lu li_li lmo lo_la lol_us lt_lt lv_lv lzh mk_mk mn_mn \
    ms_my mt_mt nah nds_de nl_be nl_nl nn_no no_no oc_fr ovd pl_pl pls pt_br pt_pt qcb_es qid qya_aa ro_ro rpr ru_ru ry_ua sah_sah se_no sk_sk \
    sl_si so_so sq_al sr_cs sr_sp sv_se sxu szl ta_in th_th tl_ph tlh_aa tok tr_tr tt_ru tzo_mx uk_ua uz_uz val_es vec_it vi_vn vp_vl vro yi_de \
    yo_ng zh_cn zh_hk zh_tw zlm_arab";

fn heading(language: &str) -> &'static str {
    let tongue = language.split('_').next().unwrap_or(language);
    HEADINGS.iter().find(|(t, _)| *t == tongue).map_or(ENGLISH, |(_, h)| h)
}

/// The pack's files that say so, by path. A plugin may have texts of its own in the same file
/// (`own`, the files plugins give for the pack): they stay, and what they say counts.
pub fn java_files(own: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, Vec<u8>> {
    let file = |language: &str| {
        let path = format!("assets/minecraft/lang/{language}.json");
        let mut texts: serde_json::Map<String, serde_json::Value> = own.get(&path).and_then(|f| serde_json::from_slice(f).ok()).unwrap_or_default();
        texts.entry(KEY).or_insert_with(|| heading(language).into());
        (path, serde_json::to_vec(&texts).unwrap_or_default())
    };
    LANGUAGES.split_whitespace().map(file).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_a_heading() {
        let theirs = br#"{"block.minecraft.stone":"Rock"}"#.to_vec();
        let own = BTreeMap::from([("assets/minecraft/lang/en_us.json".to_string(), theirs), ("assets/minecraft/lang/de_de.json".to_string(), format!("{{\"{KEY}\":\"Los!\"}}").into_bytes())]);
        let files = java_files(&own);
        assert_eq!(files.len(), 145);
        let says = |language: &str, key: &str| serde_json::from_slice::<serde_json::Value>(&files[&format!("assets/minecraft/lang/{language}.json")]).unwrap()[key].as_str().map(str::to_string);
        assert_eq!(says("en_us", KEY).as_deref(), Some("Notice"));
        assert_eq!(says("en_us", "block.minecraft.stone").as_deref(), Some("Rock"));
        assert_eq!(says("de_de", KEY).as_deref(), Some("Los!"));
        assert_eq!(says("de_at", KEY).as_deref(), Some("Hinweis"));
        assert_eq!(says("tlh_aa", KEY).as_deref(), Some("Notice"));
        assert!(HEADINGS.is_sorted() && HEADINGS.iter().all(|(t, _)| LANGUAGES.split_whitespace().any(|l| l.split('_').next() == Some(t))));
    }
}
