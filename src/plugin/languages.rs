//! What plugins say in several languages (`content.languages` in the plugin API): texts of their
//! own, which `server.translate` finds, and the names of what they add, which each player's game
//! shows in its own language.
//!
//! A plugin gives texts by keys. The names have the keys `item.<name>`, `block.<name>`,
//! `entity.<name>` and `enchantment.<name>`, and `name` is the plugin's own. Where text goes to a
//! Java client such a name is a translation with the key `item.<plugin>.<name>`, which the Java
//! resource pack has in every language, and with the plain name for whoever has no pack.
//! Bedrock's games look a block's name up in the pack by themselves, and are told an item's name
//! as they join.

use super::LanguageTexts;
use super::content::{JavaFiles, Registry};
use crate::game::item::ItemStack;
use crate::nbt::Tag;
use crate::text::Text;
use crate::vanilla::languages::{Words, named};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A plugin's texts by language (`de_de`) and key.
pub type Texts = BTreeMap<String, BTreeMap<String, String>>;

/// All the texts of a plugin together.
const MAX_BYTES: usize = 16 << 20;
const MAX_LANGUAGES: usize = 256;

const ENGLISH: &str = "en_us";
/// What plugins add that has a name, and so what the keys of names start with.
const KINDS: [&str; 7] = ["item", "block", "entity", "enchantment", "song", "horn", "painting"];

/// Java's languages that are spoken in more than one place. (Those of the same tongue stand in
/// for one another. English does not need it: a game falls back to that of the United States.)
const KIN: [&str; 24] = [
    "be_by", "be_latn", "de_at", "de_ch", "de_de", "es_ar", "es_cl", "es_ec", "es_es", "es_mx", "es_uy", "es_ve", "fr_ca", "fr_ch", "fr_fr", "nl_be", "nl_nl",
    "pt_br", "pt_pt", "sr_cs", "sr_sp", "zh_cn", "zh_hk", "zh_tw",
];

/// The languages of Bedrock's game. A pack has to have texts for each: a game whose language is
/// not among them shows the keys.
pub const BEDROCK: [&str; 29] = [
    "bg_BG", "cs_CZ", "da_DK", "de_DE", "el_GR", "en_GB", "en_US", "es_ES", "es_MX", "fi_FI", "fr_CA", "fr_FR", "hu_HU", "id_ID", "it_IT", "ja_JP", "ko_KR",
    "nb_NO", "nl_NL", "pl_PL", "pt_BR", "pt_PT", "ru_RU", "sk_SK", "sv_SE", "tr_TR", "uk_UA", "zh_CN", "zh_TW",
];

/// The tongue of a language: `de` of `de_at`.
fn tongue(language: &str) -> &str {
    language.split('_').next().unwrap_or(language)
}

/// The languages to look for a text in, the best one first: the language itself, those of the
/// same tongue. English comes after them where `english` says so.
fn nearest<'a>(texts: &'a Texts, language: &str, english: bool) -> impl Iterator<Item = &'a BTreeMap<String, String>> {
    let kin = move |l: &str| l != language && l != ENGLISH && tongue(l) == tongue(language);
    let us = (english || tongue(language) == "en").then(|| texts.get(ENGLISH)).flatten().filter(|_| language != ENGLISH);
    let (first, last) = if tongue(language) == "en" { (us, None) } else { (None, us) };
    texts.get(language).into_iter().chain(first).chain(texts.iter().filter(move |(l, _)| kin(l)).map(|(_, t)| t)).chain(last)
}

/// A plugin's text in a language, or in what comes nearest to it.
pub fn text<'a>(texts: &'a Texts, language: &str, key: &str) -> Option<&'a str> {
    nearest(texts, language, true).find_map(|t| t.get(key)).map(String::as_str)
}

/// A plugin's text, or the game's, in a language with what stands for its `%s`. None if there is
/// no such key.
pub fn translate(texts: &Texts, key: &str, args: Vec<String>, language: &str) -> Option<String> {
    let args = args.into_iter().map(Text::plain).collect();
    match text(texts, language, key) {
        // (A key nobody has, with the text to use in its place.)
        Some(own) => Some(Text::tr("", args).or(own).to_legacy_in(language)),
        None if crate::text::lang().contains_key(key) => Some(Text::tr(key, args).to_legacy_in(language)),
        None => None,
    }
}

/// A plugin's texts from what it declares, with everything wrong left out.
pub fn read(plugin: &str, list: Vec<LanguageTexts>, notes: &mut Vec<String>) -> Texts {
    let mut all = Texts::new();
    let mut bytes = 0;
    for l in list {
        let language = named(&l.language);
        let why = match () {
            _ if language == ENGLISH && !l.language.eq_ignore_ascii_case(ENGLISH) && !l.language.eq_ignore_ascii_case("en-us") => {
                Some("that is not a language's name (de_de, pt_br)".to_string())
            }
            _ if bytes + l.texts.len() > MAX_BYTES => Some(format!("a plugin's texts together are at most {} MiB", MAX_BYTES >> 20)),
            _ if all.len() >= MAX_LANGUAGES => Some(format!("a plugin has texts in at most {MAX_LANGUAGES} languages")),
            _ => None,
        };
        let read = why.map_or_else(|| serde_json::from_str(&l.texts).map_err(|e| format!("they are not a JSON object with a text for each key: {e}")), Err);
        match read {
            Ok(texts) => {
                let texts: BTreeMap<String, String> = texts;
                bytes += l.texts.len();
                // (Of a text that is there twice the first one counts, as of everything else.)
                let into = all.entry(language).or_default();
                texts.into_iter().for_each(|(k, v)| {
                    into.entry(k).or_insert(v);
                });
            }
            Err(why) => notes.push(format!("the texts of {plugin} in \"{}\" are left out: {why}", l.language)),
        }
    }
    all
}

/// The names of what all the plugins add, in the languages they have them in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Names {
    /// By plugin, only those that have any, and only the names.
    texts: BTreeMap<String, Texts>,
    /// The keys of names there is a text for, as Java clients know them (`item.gems.ruby`).
    keys: BTreeSet<String>,
    /// What packs for Java's game say (`plugin::java_pack`), by language and by any key.
    packs: BTreeMap<String, Words>,
}

/// The key a Java client knows a name by.
pub fn key(kind: &str, id: &str) -> String {
    let (plugin, name) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("{kind}.{plugin}.{name}")
}

/// The kind of thing a text's key names, and the rest of the key.
fn kind_of(key: &str) -> Option<(&str, &str)> {
    key.split_once('.').filter(|(kind, name)| KINDS.contains(kind) && !name.is_empty())
}

impl Names {
    pub fn new(plugins: Vec<(String, Arc<Texts>)>) -> Names {
        let mut names = Names::default();
        for (plugin, texts) in plugins {
            let is_name = |k: &str| k == "name" || kind_of(k).is_some();
            let of = |t: &BTreeMap<String, String>| t.iter().filter(|(k, _)| is_name(k)).map(|(k, v)| (k.clone(), v.clone())).collect::<BTreeMap<_, _>>();
            let texts: Texts = texts.iter().map(|(l, t)| (l.clone(), of(t))).filter(|(_, t)| !t.is_empty()).collect();
            let own = texts.values().flat_map(|t| t.keys()).filter_map(|k| kind_of(k));
            names.keys.extend(own.map(|(kind, name)| format!("{kind}.{plugin}.{name}")));
            if !texts.is_empty() {
                names.texts.insert(plugin, texts);
            }
        }
        names
    }

    /// With the words of packs for Java's game.
    pub fn with(mut self, packs: Texts) -> Names {
        self.packs = packs.into_iter().map(|(language, words)| (language, Words::of(words))).collect();
        self
    }

    /// The word of a pack in just this language. It goes before the game's own, which it may change.
    pub fn of_packs(&self, key: &str, language: &str) -> Option<&str> {
        self.packs.get(language)?.get(key)
    }

    /// Whether plugins have no names to translate.
    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }

    /// A name by the key Java clients know it by, in a language or what comes nearest to it.
    pub fn get(&self, key: &str, language: &str) -> Option<&str> {
        if !self.keys.contains(key) {
            return None;
        }
        let (kind, rest) = key.split_once('.')?;
        let (plugin, name) = rest.split_once('.')?;
        text(self.texts.get(plugin)?, language, &format!("{kind}.{name}"))
    }

    /// The plugin's own name in a language, for whoever has it in any.
    pub fn plugin(&self, plugin: &str, language: &str) -> Option<&str> {
        text(self.texts.get(plugin)?, language, "name")
    }

    /// A name for text that players read: in each one's own language on Java, if the plugin has
    /// it in any.
    pub fn shown(&self, kind: &str, id: &str, display: &str) -> Text {
        let key = key(kind, id);
        if self.keys.contains(&key) { Text::key_or(&key, display) } else { Text::plain(display) }
    }

    /// The same as a data pack's file has it.
    pub fn shown_json(&self, kind: &str, id: &str, display: &str) -> serde_json::Value {
        let key = key(kind, id);
        if self.keys.contains(&key) { serde_json::json!({ "translate": key, "fallback": display }) } else { display.into() }
    }

    /// The Java pack's texts: a file for each language, and for those of the same tongue.
    pub fn java_files(&self, out: &mut impl JavaFiles) {
        for (plugin, texts) in &self.texts {
            let kin = KIN.into_iter().filter(|l| texts.keys().any(|t| tongue(t) == tongue(l)));
            let languages: BTreeSet<&str> = texts.keys().map(String::as_str).chain(kin).collect();
            for language in languages {
                let mut file: BTreeMap<String, &str> = BTreeMap::new();
                for (k, v) in nearest(texts, language, false).flatten() {
                    if let Some((kind, name)) = kind_of(k) {
                        file.entry(format!("{kind}.{plugin}.{name}")).or_insert(v);
                    }
                }
                if !file.is_empty() {
                    out.file(&format!("assets/{plugin}/lang/{language}.json"), &serde_json::to_vec(&file).unwrap_or_default());
                }
            }
        }
    }

    /// The Bedrock pack's texts: a file for each of the game's languages with every name.
    /// `lines` are the names by the keys that game knows them by, each with its key on Java, if it
    /// has one, and what it is called otherwise.
    pub fn bedrock_files(&self, lines: &[(String, Line, String)], files: &mut Vec<(String, Vec<u8>)>) {
        for language in BEDROCK {
            let java = named(language);
            let mut file = String::new();
            for (key, what, display) in lines {
                let name = match what {
                    Line::Thing(java_key) => self.get(java_key, &java),
                    Line::Plugin(id) => self.plugin(id, &java),
                };
                // (A line is a text's end.)
                let name = name.map_or_else(|| display.clone(), |n| n.split_whitespace().collect::<Vec<_>>().join(" "));
                file.push_str(&format!("{key}={name}\n"));
            }
            files.push((format!("texts/{language}.lang"), file.into_bytes()));
        }
        files.push(("texts/languages.json".into(), serde_json::to_vec(&BEDROCK.as_slice()).unwrap_or_default()));
    }
}

/// What a line of Bedrock's texts names.
pub enum Line {
    /// By its key on Java.
    Thing(String),
    Plugin(String),
}

impl Registry {
    /// The key of a plugin item's name on Java.
    pub fn name_key(&self, item: &super::content::Item) -> String {
        key(if item.block.is_some() && !item.bucket { "block" } else { "item" }, &item.id)
    }

    /// What a Java client is told a plugin item's stack is called, in place of the plain name
    /// the stack has.
    pub fn java_name(&self, s: &ItemStack, name: &Tag) -> Option<Tag> {
        if self.names.is_empty() || s.id != self.carrier {
            return None;
        }
        let item = self.of(s).filter(|item| name.as_str() == Some(&item.display))?;
        let key = self.name_key(item);
        self.names.keys.contains(&key).then(|| Text::key_or(&key, &item.display).0)
    }

    /// Turns that back in a stack that comes from a client.
    pub fn without_java_name(&self, s: &mut ItemStack) {
        if self.names.is_empty() || s.id != self.carrier {
            return;
        }
        let Some(item) = self.of(s) else { return };
        let ours = |name: &Tag| name.as_compound().is_some_and(|c| c.str("translate") == Some(&self.name_key(item)));
        if s.component("item_name").is_some_and(ours) {
            let display = item.display.clone();
            s.set_component("item_name", Tag::String(display));
        }
    }

    /// A plugin item's name in a language.
    pub fn item_name(&self, item: &super::content::Item, language: &str) -> String {
        self.names.get(&self.name_key(item), language).unwrap_or(&item.display).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::super::content::{Declared, check, tests::with_content};
    use super::*;

    fn texts(list: &[(&str, &str)]) -> (Texts, Vec<String>) {
        let mut notes = Vec::new();
        let list = list.iter().map(|(l, t)| LanguageTexts { language: l.to_string(), texts: t.to_string() }).collect();
        (read("gems", list, &mut notes), notes)
    }

    #[test]
    fn a_text_comes_in_the_nearest_language() {
        let (t, notes) = texts(&[
            ("en_US", r#"{"hi":"Hi","bye":"Bye"}"#),
            ("de-DE", r#"{"hi":"Hallo"}"#),
            ("de_at", r#"{"hi":"Servus"}"#),
            ("en_gb", r#"{"hi":"Good day"}"#),
        ]);
        assert!(notes.is_empty(), "{notes:?}");
        for (language, hi) in
            [("en_us", "Hi"), ("de_de", "Hallo"), ("de_at", "Servus"), ("de_ch", "Servus"), ("en_gb", "Good day"), ("en_au", "Hi"), ("fr_fr", "Hi")]
        {
            assert_eq!(text(&t, language, "hi"), Some(hi), "{language}");
        }
        assert_eq!((text(&t, "de_de", "bye"), text(&t, "de_de", "no")), (Some("Bye"), None));
        let (none, _) = texts(&[("de_de", r#"{"hi":"Hallo"}"#)]);
        assert_eq!(text(&none, "fr_fr", "hi"), None);
    }

    #[test]
    fn what_is_wrong_is_left_out() {
        let (t, notes) = texts(&[
            ("de_de", r#"{"a":"1"}"#),
            ("de_de", r#"{"a":"2","b":"3"}"#),
            ("../x", r#"{"a":"1"}"#),
            ("fr_fr", r#"["a"]"#),
            ("it_it", r#"{"a":{"b":"c"}}"#),
        ]);
        assert_eq!(t, Texts::from([("de_de".into(), BTreeMap::from([("a".into(), "1".into()), ("b".into(), "3".into())]))]));
        assert_eq!(notes.len(), 3, "{notes:?}");
        assert!(notes[0].contains("\"../x\"") && notes[0].contains("not a language's name"), "{notes:?}");
    }

    #[test]
    fn a_text_of_its_own_or_the_games() {
        let (t, _) = texts(&[("en_us", r#"{"paid":"%2$s coins from %1$s, §c%s!","container.chest":"Trove"}"#)]);
        let args = |a: &[&str]| a.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert_eq!(translate(&t, "paid", args(&["Ann", "3"]), "en_us").unwrap(), "3 coins from Ann, §cAnn!");
        assert_eq!(translate(&t, "container.chest", vec![], "en_us").unwrap(), "Trove", "its own first");
        assert_eq!(translate(&t, "container.barrel", vec![], "en_us").unwrap(), "Barrel");
        assert_eq!(translate(&t, "no.such.key", vec![], "en_us"), None);
        crate::vanilla::languages::put("xx_tr", &[("container.barrel", "Fass"), ("death.attack.fall", "%1$s fiel")]);
        assert_eq!(translate(&t, "container.barrel", vec![], "xx_tr").unwrap(), "Fass");
        assert_eq!(translate(&t, "death.attack.fall", args(&["Ann"]), "xx_tr").unwrap(), "Ann fiel");
        assert_eq!(translate(&t, "container.enderchest", vec![], "xx_tr").unwrap(), "Ender Chest", "what is missing is English");
    }

    /// Two items, only one of them with names, and the packs that come of it.
    #[test]
    fn both_packs_name_things_in_every_language() {
        let item = |name: &str, display: &str| ("gems".to_string(), super::super::content::tests::item(name, display));
        let (t, _) = texts(&[("de_de", r#"{"name":"Edelsteine","item.ruby":"Rubin","welcome":"Hallo"}"#), ("en_us", r#"{"item.ruby":"Ruby Gem"}"#)]);
        let declared = Declared {
            names: vec![("gems".into(), "Gems".into())],
            items: vec![item("ruby", "Ruby"), item("amber", "Amber")],
            languages: vec![("gems".into(), Arc::new(t))],
            ..Default::default()
        };
        let reg = Registry::build(check(declared), 900).unwrap();
        let file = |zip: &crate::memory::Cold, name: &str| super::super::zip::read(zip).into_iter().find(|f| f.0 == name).map(|f| String::from_utf8(f.1).unwrap());
        for language in ["de_de", "de_at", "de_ch"] {
            assert_eq!(file(&reg.java.zip, &format!("assets/gems/lang/{language}.json")).as_deref(), Some(r#"{"item.gems.ruby":"Rubin"}"#), "{language}");
        }
        assert_eq!(file(&reg.java.zip, "assets/gems/lang/en_us.json").as_deref(), Some(r#"{"item.gems.ruby":"Ruby Gem"}"#));
        assert_eq!(file(&reg.java.zip, "assets/gems/lang/fr_fr.json"), None, "that game takes the English one by itself");
        let lang = |l: &str| file(&reg.bedrock.zip, &format!("texts/{l}.lang")).unwrap();
        assert_eq!(lang("de_DE"), "gems:itemGroup.name=Edelsteine\nitem.gems:amber.name=Amber\nitem.gems:ruby.name=Rubin\n");
        for l in ["en_US", "en_GB", "ja_JP", "nb_NO"] {
            assert_eq!(lang(l), "gems:itemGroup.name=Gems\nitem.gems:amber.name=Amber\nitem.gems:ruby.name=Ruby Gem\n", "{l}");
        }
        let all: Vec<String> = serde_json::from_str(&file(&reg.bedrock.zip, "texts/languages.json").unwrap()).unwrap();
        assert_eq!(all, BEDROCK);

        let _content = with_content(reg);
        let c = super::super::content::get().unwrap();
        // A Java client is told the key, and gives the stack back with it.
        for (id, key) in [("gems:ruby", Some("item.gems.ruby")), ("gems:amber", None)] {
            let s = c.stack(c.item(id).unwrap(), 3);
            let told = c.java_name(&s, s.component("item_name").unwrap());
            assert_eq!(told.as_ref().and_then(|t| t.as_compound()?.str("translate")), key, "{id}");
            let mut back = s.clone();
            if let Some(told) = told {
                back.set_component("item_name", told);
                assert!(!back.stacks_with(&s));
            }
            c.without_java_name(&mut back);
            assert!(back.stacks_with(&s), "{id}");
        }
        // One that was renamed keeps what it was given.
        let mut s = c.stack(c.item("gems:ruby").unwrap(), 1);
        s.set_component("item_name", Tag::String("Other".into()));
        assert_eq!(c.java_name(&s, &Tag::String("Other".into())), None);
        // The server's own text has the names too.
        let shown = c.names.shown("item", "gems:ruby", "Ruby");
        assert_eq!((shown.to_plain(), shown.to_legacy_in("de_at"), shown.to_bedrock()), ("Ruby Gem".into(), "Rubin".into(), "Ruby Gem".into()));
        assert_eq!(c.names.shown("item", "gems:amber", "Amber"), Text::plain("Amber"));
        let body = crate::bedrock::item_registry_body("de_de");
        let holds = |what: &str| body.windows(what.len()).any(|w| w == what.as_bytes());
        assert!(holds("Rubin") && !holds("Ruby Gem"));
    }

    #[test]
    fn a_block_is_named_as_its_item_is() {
        let _content = super::super::content::tests::with_test_blocks();
        let c = super::super::content::get().unwrap();
        let (block, item) = c.items.iter().filter(|i| !i.bucket).partition::<Vec<_>, _>(|i| i.block.is_some());
        assert!(block.iter().all(|i| c.name_key(i).starts_with("block.")) && item.iter().all(|i| c.name_key(i).starts_with("item.")));
    }
}
